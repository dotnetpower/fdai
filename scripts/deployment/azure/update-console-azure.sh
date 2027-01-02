#!/usr/bin/env bash
# Generic, customer-agnostic Azure Console updater powered by Release Hub (https://hub.msfdai.com).
# Zero-Python implementation (Bash + Azure CLI + jq + curl).
#
# Discovers an existing FDAI Console installation (ACA or AKS) in --resource-group,
# resolves the latest published, non-recalled SemVer release from Release Hub
# (optional Ed25519 signature verification when --hub-public-key or
# FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64 is provided), imports digest-pinned images
# (anonymous-pull compatible across tenants) or uses direct anonymous pull, runs
# fdai-pg-migrator when available, rolls out selected components in order
# (core-control-plane -> operator-service -> console-v1), verifies readback &
# health, and automatically rolls back on failure.
#
# Usage:
#   scripts/deployment/azure/update-console-azure.sh \
#     --resource-group <existing-rg> \
#     [--subscription <subscription-id>] \
#     [--runtime auto|aca|aks] \
#     [--hub-url <https://hub.msfdai.com>] \
#     [--channel <RELEASE|RELEASE_CANDIDATE|DEV|all>] \
#     [--version <semver>] \
#     [--hub-public-key <path-or-base64>] \
#     [--allow-unsigned] \
#     [--allow-dev] \
#     [--only <console-v1|operator-service|core-control-plane[,...]>] \
#     [--acr-name <target-acr>] \
#     [--direct-pull] \
#     [--ca-console-name <name>] [--ca-operator-name <name>] [--ca-core-name <name>] \
#     [--aks-cluster <name>] [--k8s-namespace <ns>] \
#     [--skip-migrations] \
#     [--skip-auth-repair] \
#     [--skip-openai-access] \
#     [--skip-observer-access] \
#     [--skip-m365-mail-app] [--skip-mail-logic-app] \
#     [--enable-mandatory-monitoring] \
#     [--edition <lite|standard|enterprise>] \
#     [--no-verify-live] \
#     [--allow-rollback] \
#     [--override-lifecycle-agent] \
#     [--allow-skew] \
#     [--accept-network-changes] \
#     [--pre-migration-dump] \
#     [--check-pull] [--check-database] [--accept-database-changes] [--without-database-backup] [--grow-database-disk <GiB>] \
#     [--installation-report on|off] \
#     [--dry-run] \
#     [--yes|-y]
#
#   scripts/deployment/azure/update-console-azure.sh \
#     --resource-group <existing-rg> --rollback <~/.fdai/update-snapshots/<ts>.json> [--return-data | --undo-return-data] [--dry-run] [--yes]
#
#   scripts/deployment/azure/update-console-azure.sh \
#     --resource-group <existing-rg> --restore-drill <plan|run|clean>
#
# --restore-drill proves that the backups of Azure Database for PostgreSQL can be read (lib/restore-drill.sh). "run" lets
# Azure restore the newest backup into a second server with a private address, reads all of it, compares its tables with
# the used database, and deletes the second server again, also when the run fails or is stopped. "plan" shows the
# resources, the time and the price first and creates nothing. "clean" deletes what an interrupted run left. The used
# database is only read, and the result is FDAI_DRILL_JSON={...}.
#
# --rollback alone takes the apps back and keeps every stored record. --return-data also takes the stored data back
# to the time right before that update; with --dry-run it only counts the records that would be missing. The replaced
# database is kept until the next update, and --undo-return-data brings it back.
#
# Every FDAI workload/job built from release images (core/operator/console, enterprise
# executor/ingestion/doc-worker, canary/cost-collector jobs, lifecycle-agent) is rolled out;
# when --only or a missing manifest digest would leave version skew the update fails closed
# unless --allow-skew. After Core is updated, missing Resource Graph reader identities are created and
# FDAI gets read-only access to every subscription (management group first, else per subscription);
# --skip-observer-access keeps the current access. A rollback snapshot is persisted (0600) under ~/.fdai/update-snapshots/.
#
# Azure OpenAI: each app that is configured for Azure OpenAI is checked for the keyless data-plane role
# on that account. Missing roles are listed in the plan and granted after approval; when the caller may
# not grant them the update continues and prints the command for an Azure RBAC admin.
#
# AI model: when no app has a usable model, the plan says so, and the update connects an existing model or
# creates an account with one chat model (billed per token, no fixed cost). It never changes a model that exists
# or that somebody chose. If Azure has no quota or refuses, the update continues and says why.
# --ai-model existing only connects an existing model and is remembered; --skip-ai-model leaves all of it alone.
#
# Microsoft 365 mail: the plan lists the app registration that the Console mail card needs when
# Microsoft 365 is in another tenant. It has no permission and no secret, and it is created after approval.
# Without the right to register apps the update continues and the mail card shows the commands instead.
# --skip-m365-mail-app leaves it alone. In the same way the plan lists the Logic App and Outlook connection
# for mail through a sender account that signs in on that card; --skip-mail-logic-app leaves those alone.
#
# Mandatory monitoring: the plan reports whether Core collects on a schedule. An update never changes that
# setting by itself; --enable-mandatory-monitoring turns it on, also when it was turned off before.
#
# Edition: an update keeps the installed edition. --edition changes the menus of the Console and the Operator API
# and nothing else: stored data, apps and roles stay. Standard and Enterprise need an entitlement for actions;
# without one the Console says so on every page and FDAI only observes.
#
# Installation report: at the end the script tells the Release Hub the subscription ID, version, region, that this was
# an update, and a hash of the subscription and resource group name. It also does so when everything is already current.
# --installation-report off sends nothing and is remembered in the resource group tag fdai-installation-report.
#
# Changes made by hand: the plan lists what is different from the end of the last installation or update, and
# what this update does with it: KEEP (settings, replicas, tags), REPLACE (another image), RESTORE (a stopped
# app or revision starts again) or STOP. STOP means that the update cannot work, for example without the route
# or peering to the firewall, so it ends before the first change with exit code 3 and prints the commands that
# repair it. --accept-network-changes goes on although the network was changed.
#
# Database: before the first change a job next to the database runs the missing migrations against the real data and
# rolls them back. The update stops with exit code 3, and nothing is changed, when stored rows break a new rule, when
# somebody changed a table by hand, when there is too little space, or when stored data would be removed. It then
# prints the reason as FDAI_DATABASE_JSON={...}. --check-database with --dry-run runs only this check: it copies the
# migrator image into the registry and starts one job that it deletes again. --accept-database-changes agrees to
# the removal. --grow-database-disk enlarges the disk of Azure Database for PostgreSQL, which cannot shrink again.
# A database in the installation itself is backed up into its volume first (fdai-pre-update.dump).
#
# Network of the apps: --check-pull with --dry-run starts one small job in the environment of the apps, with an image that
# runs there now, and deletes it again. It shows whether Azure can sign in and get an image through the firewall, and
# tries the addresses several times. The result is FDAI_PULL_JSON={...}; "not_checked" means that nothing tried it. An
# update tries every new image this way before it changes the database. A stopped firewall ends both with exit code 3.
# On AKS neither runs.
#
# A stopped AKS cluster ends the run with exit code 2 and prints the command that starts it.
#
# Exit codes: 0 ok, 1 failure (auto-rolled back), 2 usage/precondition, 3 guard (downgrade /
#             lifecycle agent / skew), 4 rollback verification failed (manual action required).

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail
set +x
umask 077
export AZURE_EXTENSION_USE_DYNAMIC_INSTALL=yes_without_prompt

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
_FDAI_AZ_COMMON_LIB="${FDAI_AZ_COMMON_LIB:-$(dirname "${BASH_SOURCE[0]}")/lib/az-common.sh}"
if [[ ! -r "$_FDAI_AZ_COMMON_LIB" ]]; then
  echo "ERROR: missing shared helper library '${_FDAI_AZ_COMMON_LIB}' (lib/az-common.sh must ship next to this script)." >&2
  exit 2
fi
# shellcheck source=lib/az-common.sh
source "$_FDAI_AZ_COMMON_LIB"
# shellcheck source=lib/observer-access.sh
source "$(dirname "$_FDAI_AZ_COMMON_LIB")/observer-access.sh"
# shellcheck source=lib/key-vault.sh
source "$(dirname "$_FDAI_AZ_COMMON_LIB")/key-vault.sh"
# shellcheck source=lib/manual-changes.sh
source "$(dirname "$_FDAI_AZ_COMMON_LIB")/manual-changes.sh"
# shellcheck source=lib/private-endpoint.sh
source "$(dirname "$_FDAI_AZ_COMMON_LIB")/private-endpoint.sh"
# shellcheck source=lib/access-record.sh
source "$(dirname "$_FDAI_AZ_COMMON_LIB")/access-record.sh"
# shellcheck source=lib/ai-model.sh
source "$(dirname "$_FDAI_AZ_COMMON_LIB")/ai-model.sh"
# shellcheck source=lib/pull-check.sh
source "$(dirname "$_FDAI_AZ_COMMON_LIB")/pull-check.sh"
# shellcheck source=lib/database-update.sh
source "$(dirname "$_FDAI_AZ_COMMON_LIB")/database-update.sh"
# shellcheck source=lib/update-database-job.sh
source "$(dirname "$_FDAI_AZ_COMMON_LIB")/update-database-job.sh"
# shellcheck source=lib/update-return.sh
source "$(dirname "$_FDAI_AZ_COMMON_LIB")/update-return.sh"
# shellcheck source=lib/restore-drill.sh
source "$(dirname "$_FDAI_AZ_COMMON_LIB")/restore-drill.sh"
# shellcheck source=lib/edition.sh
source "$(dirname "$_FDAI_AZ_COMMON_LIB")/edition.sh"
FDAI_LOG_TAG="update-console-azure"

RG=""
SUBSCRIPTION_ID=""
RUNTIME="auto"
OFFICIAL_HUB_URL="https://hub.msfdai.com"
# Public half of the key that signs the catalog of OFFICIAL_HUB_URL. It only checks signatures, so
# it isn't a secret. hub_azure_update.rs of Lifecycle Hub holds the same value.
OFFICIAL_HUB_PUBLIC_KEY_B64="jT2wdTLfB1nXCKVoythUVr0vk1hga6iGmS/3sfMX5YU="
HUB_URL="${FDAI_RELEASE_HUB_URL:-$OFFICIAL_HUB_URL}"
CHANNEL="${FDAI_RELEASE_CHANNEL:-RELEASE}"
TARGET_VERSION=""
HUB_PUBLIC_KEY="${FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64:-}"
ALLOW_UNSIGNED="${FDAI_ALLOW_UNSIGNED_UPDATE_CATALOG:-0}"
ALLOW_DEV="${FDAI_ALLOW_DEV_UPDATE:-0}"
ONLY_RAW=""
ACR_NAME_OVERRIDE=""
DIRECT_PULL=0
CA_CONSOLE_OVERRIDE=""
CA_OPERATOR_OVERRIDE=""
CA_CORE_OVERRIDE=""
AKS_CLUSTER_OVERRIDE=""
K8S_NAMESPACE="fdai"
SKIP_MIGRATIONS=0
SKIP_AUTH_REPAIR=0
SKIP_OPENAI_ACCESS=0
SKIP_AI_MODEL="${FDAI_SKIP_AI_MODEL:-0}"
AI_MODEL_MODE="${FDAI_AI_MODEL:-}" # empty: the choice of the installation, otherwise auto
SKIP_OBSERVER_ACCESS="${FDAI_SKIP_OBSERVER_ACCESS:-0}"
SKIP_M365_MAIL_APP="${FDAI_SKIP_M365_MAIL_APP:-0}"
SKIP_MAIL_LOGIC_APP="${FDAI_SKIP_MAIL_LOGIC_APP:-0}"
ENABLE_MANDATORY_MONITORING=0
VERIFY_LIVE=1
ALLOW_ROLLBACK=0
OVERRIDE_LIFECYCLE_AGENT=0
ALLOW_SKEW=0
ACCEPT_NETWORK_CHANGES=0
PRE_MIGRATION_DUMP=0
CHECK_DATABASE=0
CHECK_PULL=0
ACCEPT_DATABASE_CHANGES=0
WITHOUT_DATABASE_BACKUP=0
GROW_DATABASE_DISK=""
ROLLBACK_SNAPSHOT=""
DRY_RUN=0
AUTO_YES=0
EXIT_ROLLBACK_UNVERIFIED=4

TEMP_FILES=()
_CLEANUP_DONE=0
UPDATE_STAGE=""
REPORT_STATE_ON_EXIT=0
# Command that deletes the job of a database check. Everything a check does is rolled back, so it can end at any time.
DB_CHECK_JOB_DELETE=()

# update_stage <name>: ends the current stage and starts the next. The Hub measures the time of each stage.
update_stage() {
  [[ -z "$UPDATE_STAGE" ]] || echo "FDAI_STAGE_DONE=${UPDATE_STAGE}"
  UPDATE_STAGE="$1"
  [[ -z "$1" ]] || echo "FDAI_STAGE_START=$1"
}

cleanup() {
  local rc="${1:-$?}"
  if [[ "$_CLEANUP_DONE" -eq 1 ]]; then
    exit "$rc"
  fi
  _CLEANUP_DONE=1
  # A run that failed after its first change still says what runs now.
  if [[ "$REPORT_STATE_ON_EXIT" -eq 1 ]]; then print_final_state || true; fi
  for tf in "${TEMP_FILES[@]}"; do
    [[ -n "$tf" && -e "$tf" ]] && rm -rf "$tf"
  done
  # The job of the pull check holds nothing, so it goes in every case.
  [[ "${#PULL_CLEANUP[@]}" -eq 0 ]] || "${PULL_CLEANUP[@]}"
  return_cleanup
  drill_end "$rc"
  if [[ "$rc" -ge 130 && "${#DB_CHECK_JOB_DELETE[@]}" -gt 0 ]]; then "${DB_CHECK_JOB_DELETE[@]}" </dev/null >/dev/null 2>&1 || true; fi
  fdai_release_install_lock
  exit "$rc"
}
trap 'cleanup $?' EXIT
trap 'cleanup 130' INT
trap 'cleanup 143' TERM

usage() {
  awk 'NR == 1 { next } /^#/ { sub(/^# ?/, ""); print; next } { exit }' "$0"
}

require_opt_arg() {
  if [[ "$2" -lt 2 ]]; then
    echo "ERROR: option '$1' requires a value." >&2
    exit 2
  fi
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --resource-group|-g) require_opt_arg "$1" "$#"; RG="$2"; shift 2 ;;
    --subscription|-s) require_opt_arg "$1" "$#"; SUBSCRIPTION_ID="$2"; shift 2 ;;
    --runtime|-r) require_opt_arg "$1" "$#"; RUNTIME="${2,,}"; shift 2 ;;
    --hub-url|--release-hub-url) require_opt_arg "$1" "$#"; HUB_URL="${2%/}"; shift 2 ;;
    --channel) require_opt_arg "$1" "$#"; CHANNEL="$2"; shift 2 ;;
    --version|--release-version) require_opt_arg "$1" "$#"; TARGET_VERSION="$2"; shift 2 ;;
    --hub-public-key) require_opt_arg "$1" "$#"; HUB_PUBLIC_KEY="$2"; shift 2 ;;
    --allow-unsigned) ALLOW_UNSIGNED=1; shift ;;
    --allow-dev) ALLOW_DEV=1; shift ;;
    --only|--component) require_opt_arg "$1" "$#"; ONLY_RAW="$2"; shift 2 ;;
    --acr-name) require_opt_arg "$1" "$#"; ACR_NAME_OVERRIDE="$2"; shift 2 ;;
    --direct-pull) DIRECT_PULL=1; shift ;;
    --ca-console-name) require_opt_arg "$1" "$#"; CA_CONSOLE_OVERRIDE="$2"; shift 2 ;;
    --ca-operator-name) require_opt_arg "$1" "$#"; CA_OPERATOR_OVERRIDE="$2"; shift 2 ;;
    --ca-core-name) require_opt_arg "$1" "$#"; CA_CORE_OVERRIDE="$2"; shift 2 ;;
    --aks-cluster) require_opt_arg "$1" "$#"; AKS_CLUSTER_OVERRIDE="$2"; shift 2 ;;
    --k8s-namespace) require_opt_arg "$1" "$#"; K8S_NAMESPACE="$2"; shift 2 ;;
    --skip-migrations) SKIP_MIGRATIONS=1; shift ;;
    --skip-auth-repair) SKIP_AUTH_REPAIR=1; shift ;;
    --skip-openai-access) SKIP_OPENAI_ACCESS=1; shift ;;
    --ai-model) require_opt_arg "$1" "$#"; AI_MODEL_MODE="${2,,}"; shift 2 ;;
    --skip-ai-model) SKIP_AI_MODEL=1; shift ;;
    --skip-observer-access) SKIP_OBSERVER_ACCESS=1; shift ;;
    --skip-m365-mail-app) SKIP_M365_MAIL_APP=1; shift ;;
    --skip-mail-logic-app) SKIP_MAIL_LOGIC_APP=1; shift ;;
    --enable-mandatory-monitoring) ENABLE_MANDATORY_MONITORING=1; shift ;;
    --edition)
      require_opt_arg "$1" "$#"
      EDITION_WANTED="$(fdai_edition_id "$2")" || { echo "ERROR: --edition must be lite, standard or enterprise, got '$2'." >&2; exit 2; }
      shift 2
      ;;
    --no-verify-live) VERIFY_LIVE=0; shift ;;
    --allow-rollback) ALLOW_ROLLBACK=1; shift ;;
    --override-lifecycle-agent) OVERRIDE_LIFECYCLE_AGENT=1; shift ;;
    --allow-skew) ALLOW_SKEW=1; shift ;;
    --accept-network-changes) ACCEPT_NETWORK_CHANGES=1; shift ;;
    --pre-migration-dump) PRE_MIGRATION_DUMP=1; shift ;;
    --check-database) CHECK_DATABASE=1; shift ;;
    --check-pull) CHECK_PULL=1; shift ;;
    --restore-drill)
      require_opt_arg "$1" "$#"
      [[ "$2" =~ ^(plan|run|clean)$ ]] || { echo "ERROR: --restore-drill must be plan, run or clean, got '$2'." >&2; exit 2; }
      # A drill never updates anything, whatever else was asked for.
      RESTORE_DRILL="$2" DRY_RUN=1 SKIP_MIGRATIONS=0
      shift 2
      ;;
    --accept-database-changes) ACCEPT_DATABASE_CHANGES=1; shift ;;
    --without-database-backup) WITHOUT_DATABASE_BACKUP=1; shift ;;
    --grow-database-disk) require_opt_arg "$1" "$#"; GROW_DATABASE_DISK="$2"; shift 2 ;;
    --installation-report) require_opt_arg "$1" "$#"; fdai_installation_report_option "$2" || exit 2; shift 2 ;;
    --rollback) require_opt_arg "$1" "$#"; ROLLBACK_SNAPSHOT="$2"; shift 2 ;;
    --return-data) RETURN_DATA=1; shift ;;
    --undo-return-data) RETURN_UNDO=1; shift ;;
    --dry-run) DRY_RUN=1; shift ;;
    --yes|-y) AUTO_YES=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "ERROR: unknown argument '$1'" >&2; usage >&2; exit 2 ;;
  esac
done

# ---------------------------------------------------------------------------
# Input validation
# ---------------------------------------------------------------------------
if [[ -z "$RG" || "$RG" == -* || ! "$RG" =~ ^[A-Za-z0-9._()-]{1,90}$ ]]; then
  echo "ERROR: a valid --resource-group is required (must not start with '-')." >&2
  exit 2
fi

if [[ ! "$AI_MODEL_MODE" =~ ^(|auto|existing)$ ]]; then
  echo "ERROR: --ai-model must be 'auto' or 'existing' (got '${AI_MODEL_MODE}')" >&2
  exit 2
fi

if [[ "$CHECK_PULL" -eq 1 && "$DRY_RUN" -ne 1 ]]; then
  echo "ERROR: --check-pull belongs to --dry-run. An update always tries whether the apps can get the new images." >&2
  exit 2
fi
if [[ "$CHECK_DATABASE" -eq 1 && ( "$DRY_RUN" -ne 1 || "$SKIP_MIGRATIONS" -eq 1 ) ]]; then
  echo "ERROR: --check-database belongs to --dry-run and needs the migrations. An update always checks the database." >&2
  exit 2
fi
if [[ -n "$GROW_DATABASE_DISK" ]]; then
  if [[ " $FDAI_DB_DISK_SIZES " != *" ${GROW_DATABASE_DISK} "* ]]; then
    echo "ERROR: --grow-database-disk must be one of ${FDAI_DB_DISK_SIZES} (GiB)." >&2
    exit 2
  fi
  if [[ "$SKIP_MIGRATIONS" -eq 1 ]]; then
    echo "ERROR: --grow-database-disk needs the migrations (omit --skip-migrations)." >&2
    exit 2
  fi
fi

case "$RUNTIME" in
  auto|aca|aks) ;;
  container-apps) RUNTIME="aca" ;;
  *) echo "ERROR: --runtime must be auto, aca, or aks (got '${RUNTIME}')" >&2; exit 2 ;;
esac

if [[ ! "$HUB_URL" =~ ^https://[A-Za-z0-9.-]+(:[0-9]{1,5})?$ ]]; then
  echo "ERROR: --hub-url must be an HTTPS origin (got '${HUB_URL}')" >&2
  exit 2
fi

if [[ -n "$TARGET_VERSION" && ! "$TARGET_VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+([+-][0-9A-Za-z.-]+)?$ ]]; then
  echo "ERROR: --version must be canonical SemVer (got '${TARGET_VERSION}')" >&2
  exit 2
fi

if [[ -n "$ACR_NAME_OVERRIDE" && ! "$ACR_NAME_OVERRIDE" =~ ^[a-z0-9]{5,50}$ ]]; then
  echo "ERROR: --acr-name must be 5..50 lowercase alphanumeric characters (got '${ACR_NAME_OVERRIDE}')" >&2
  exit 2
fi

case "${CHANNEL^^}" in
  RELEASE|RELEASE_CANDIDATE|ALL) ;;
  DEV)
    if [[ "${ALLOW_DEV:-0}" != "1" ]]; then
      echo "ERROR: --channel DEV is blocked by default for customer updates; pass --allow-dev (or set FDAI_ALLOW_DEV_UPDATE=1) to opt in." >&2
      exit 2
    fi
    ;;
  *)
    echo "ERROR: --channel must be RELEASE, RELEASE_CANDIDATE, DEV, or all (got '${CHANNEL}')" >&2
    exit 2
    ;;
esac

# Resolve ordered component list (always applied in safe order: core -> operator -> console
# -> enterprise/agent workloads -> jobs built from release images)
ALL_COMPONENTS=("core-control-plane" "operator-service" "console-v1")
EXTRA_COMPONENTS=("isolated-executor" "document-ingestion-api" "document-processing-worker" "lifecycle-agent")
SELECTED_COMPONENTS=()
declare -A COMP_SELECTED=()

normalize_component_name() {
  case "${1,,}" in
    core|core-control-plane|fdai-core-control-plane) echo "core-control-plane" ;;
    operator|operator-api|operator-service|fdai-operator-service) echo "operator-service" ;;
    console|console-web|console-v1|fdai-console-v1|web) echo "console-v1" ;;
    executor|isolated-executor|fdai-isolated-executor) echo "isolated-executor" ;;
    ingestion|document-ingestion-api|fdai-document-ingestion-api) echo "document-ingestion-api" ;;
    doc-worker|document-processing-worker|fdai-document-processing-worker) echo "document-processing-worker" ;;
    agent|lifecycle-agent|fdai-lifecycle-agent) echo "lifecycle-agent" ;;
    *) return 1 ;;
  esac
}

if [[ -z "$ONLY_RAW" ]]; then
  for c in "${ALL_COMPONENTS[@]}" "${EXTRA_COMPONENTS[@]}"; do
    COMP_SELECTED["$c"]=1
  done
  SELECTED_COMPONENTS=("${ALL_COMPONENTS[@]}")
else
  IFS=',' read -r -a _raw_comps <<<"$ONLY_RAW"
  for raw_c in "${_raw_comps[@]}"; do
    raw_c="${raw_c// /}"
    [[ -z "$raw_c" ]] && continue
    norm="$(normalize_component_name "$raw_c" || true)"
    if [[ -z "$norm" ]]; then
      echo "ERROR: unsupported component '${raw_c}' in --only (allowed: core-control-plane, operator-service, console-v1, isolated-executor, document-ingestion-api, document-processing-worker, lifecycle-agent)" >&2
      exit 2
    fi
    COMP_SELECTED["$norm"]=1
  done
  for c in "${ALL_COMPONENTS[@]}"; do
    if [[ "${COMP_SELECTED[$c]:-0}" == "1" ]]; then
      SELECTED_COMPONENTS+=("$c")
    fi
  done
  _any_sel=0
  for c in "${ALL_COMPONENTS[@]}" "${EXTRA_COMPONENTS[@]}"; do
    [[ "${COMP_SELECTED[$c]:-0}" == "1" ]] && _any_sel=1
  done
  if [[ "$_any_sel" -eq 0 ]]; then
    echo "ERROR: --only did not match any valid components." >&2
    exit 2
  fi
fi

if [[ -z "$ROLLBACK_SNAPSHOT" && $((RETURN_DATA + RETURN_UNDO)) -gt 0 ]] || [[ "$RETURN_DATA" -eq 1 && "$RETURN_UNDO" -eq 1 ]]; then
  echo "ERROR: use --rollback <snapshot> with either --return-data or --undo-return-data." >&2
  exit 2
fi
if [[ -n "$RESTORE_DRILL" && -n "$ROLLBACK_SNAPSHOT" ]]; then
  echo "ERROR: --restore-drill and --rollback cannot run together." >&2
  exit 2
fi
# The Lifecycle Hub names only the file.
[[ -z "$ROLLBACK_SNAPSHOT" || "$ROLLBACK_SNAPSHOT" == */* || -e "$ROLLBACK_SNAPSHOT" ]] || ROLLBACK_SNAPSHOT="$(fdai_secure_state_dir update-snapshots)/${ROLLBACK_SNAPSHOT}"
if [[ -n "$ROLLBACK_SNAPSHOT" && ! -r "$ROLLBACK_SNAPSHOT" ]]; then
  echo "ERROR: --rollback snapshot '${ROLLBACK_SNAPSHOT}' is not readable." >&2
  exit 2
fi

for cmd in az jq curl; do
  command -v "$cmd" >/dev/null 2>&1 || { echo "ERROR: required command '${cmd}' not found." >&2; exit 1; }
done
fdai_require_tool_versions az jq || exit 2

# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------
semver_compare() {
  # Returns -1 if $1 < $2, 0 if equal, 1 if $1 > $2 (strip leading v/V and prerelease for numeric core compare)
  local a="${1#v}"; a="${a#V}"; a="${a%%[-+]*}"
  local b="${2#v}"; b="${b#V}"; b="${b%%[-+]*}"
  local a1 a2 a3 b1 b2 b3
  IFS='.' read -r a1 a2 a3 <<<"$a"
  IFS='.' read -r b1 b2 b3 <<<"$b"
  a1="${a1:-0}"; a2="${a2:-0}"; a3="${a3:-0}"
  b1="${b1:-0}"; b2="${b2:-0}"; b3="${b3:-0}"
  if (( 10#$a1 != 10#$b1 )); then
    (( 10#$a1 < 10#$b1 )) && echo -1 || echo 1
  elif (( 10#$a2 != 10#$b2 )); then
    (( 10#$a2 < 10#$b2 )) && echo -1 || echo 1
  elif (( 10#$a3 != 10#$b3 )); then
    (( 10#$a3 < 10#$b3 )) && echo -1 || echo 1
  else
    echo 0
  fi
}

extract_image_digest() {
  local img="$1"
  if [[ "$img" == *"@sha256:"* ]]; then
    printf 'sha256:%s' "${img##*@sha256:}"
  fi
}

extract_image_tag() {
  local img="$1"
  local no_digest="${img%@*}"
  local last="${no_digest##*/}"
  if [[ "$last" == *:* ]]; then
    printf '%s' "${last##*:}"
  fi
}

extract_image_registry() {
  local img="$1"
  if [[ "$img" == */* ]]; then
    printf '%s' "${img%%/*}"
  fi
}

repo_for_component() {
  case "$1" in
    core-control-plane) echo "fdai-core-control-plane" ;;
    operator-service) echo "fdai-operator-service" ;;
    console-v1) echo "fdai-console-v1" ;;
    pg-migrator) echo "fdai-pg-migrator" ;;
    isolated-executor) echo "fdai-isolated-executor" ;;
    document-ingestion-api) echo "fdai-document-ingestion-api" ;;
    document-processing-worker) echo "fdai-document-processing-worker" ;;
    lifecycle-agent) echo "fdai-lifecycle-agent" ;;
    *) return 1 ;;
  esac
}

# component_for_image <image-ref> -> release component whose repository built the image
component_for_image() {
  local img="${1%@*}" repo
  repo="${img##*/}"
  repo="${repo%%:*}"
  case "$repo" in
    fdai-core-control-plane|core-control-plane) echo "core-control-plane" ;;
    fdai-operator-service|operator-service) echo "operator-service" ;;
    fdai-console-v1|console-v1|fdai-console-v4) echo "console-v1" ;;
    fdai-isolated-executor|isolated-executor) echo "isolated-executor" ;;
    fdai-document-ingestion-api|document-ingestion-api) echo "document-ingestion-api" ;;
    fdai-document-processing-worker|document-processing-worker) echo "document-processing-worker" ;;
    fdai-lifecycle-agent|lifecycle-agent) echo "lifecycle-agent" ;;
    *) return 1 ;;
  esac
}

k8s_container_for_component() {
  case "$1" in
    core-control-plane) echo "core-control-plane" ;;
    operator-service) echo "operator" ;;
    console-v1) echo "console-v1" ;;
    *) return 1 ;;
  esac
}

resolve_public_key_b64() {
  local raw="$1"
  [[ -z "$raw" ]] && return 0
  if [[ -f "$raw" ]]; then
    if grep -q "BEGIN PUBLIC KEY" "$raw" 2>/dev/null; then
      # Extract 32-byte raw Ed25519 key from SubjectPublicKeyInfo PEM (last 32 bytes of DER)
      openssl pkey -pubin -in "$raw" -outform DER 2>/dev/null | tail -c 32 | base64 | tr -d '\n'
    else
      tr -d '[:space:]' < "$raw"
    fi
  else
    printf '%s' "$raw" | tr -d '[:space:]'
  fi
}

# ---------------------------------------------------------------------------
# Step 1: Azure context & existing installation discovery (read-only)
# ---------------------------------------------------------------------------
if [[ -n "$SUBSCRIPTION_ID" ]]; then
  SUB_ID="$(command az account show --subscription "$SUBSCRIPTION_ID" --query id -o tsv 2>/dev/null || true)"
else
  SUB_ID="$(command az account show --query id -o tsv 2>/dev/null || true)"
fi
if [[ -z "$SUB_ID" ]]; then
  echo "ERROR: not logged in to Azure CLI or subscription unavailable. Run 'az login' first." >&2
  exit 1
fi
SUB_ID="${SUB_ID,,}"
# Scope all ARM reads/writes to SUB_ID without mutating global Azure CLI default subscription.
fdai_install_az_subscription_wrapper "$SUB_ID"
fdai_hold_install_lock "$SUB_ID" "$RG" || exit 1
fdai_init_cloud_endpoints
ARM="$FDAI_ARM_ENDPOINT"
if ! command az account get-access-token --subscription "$SUB_ID" -o none >/dev/null 2>&1; then
  echo "ERROR: Azure CLI access token is expired or unavailable for subscription '${SUB_ID}'. Run 'az login' and retry." >&2
  exit 1
fi
# The group is not needed: it can be gone already, together with what a drill left in it.
if [[ "$RESTORE_DRILL" == clean ]]; then
  _drill_rc=0
  drill_clean || _drill_rc=1
  drill_report "$([[ "$_drill_rc" -eq 0 ]] && echo ok || echo failed)"
  exit "$_drill_rc"
fi
_rg_rc=0
RG_LOCATION="$(az_read group show -n "$RG" --query location -o tsv)" || _rg_rc=$?
if [[ "$_rg_rc" -eq 3 ]]; then
  echo "ERROR: resource group '${RG}' not found in subscription '${SUB_ID}'." >&2
  exit 1
elif [[ "$_rg_rc" -ne 0 || -z "$RG_LOCATION" ]]; then
  echo "ERROR: could not read resource group '${RG}' (location lookup failed; refusing to guess a region)." >&2
  exit 1
fi

SNAPSHOT_DIR="$(fdai_secure_state_dir update-snapshots)"

# ---------------------------------------------------------------------------
# Workload operation helpers (rollout / readback / rollback). Target entries are kept in
# index-aligned arrays so core/operator/console, enterprise workloads, agent, and jobs built
# from release images share one rollout + verified-rollback path.
# ---------------------------------------------------------------------------
T_COMP=(); T_KIND=(); T_NAME=(); T_CONTAINER=(); T_CUR_IMG=(); T_PREV_REV=(); T_MODE=(); T_TGT_IMG=()

add_target() {
  # add_target <component> <app|job|deploy|cronjob> <name> <container> <current-image> <prev-revision> [revisions-mode]
  T_COMP+=("$1"); T_KIND+=("$2"); T_NAME+=("$3"); T_CONTAINER+=("$4"); T_CUR_IMG+=("$5"); T_PREV_REV+=("$6")
  T_MODE+=("${7:-Single}"); T_TGT_IMG+=("")
}

set_workload_image() {
  # set_workload_image <kind> <name> <container> <image> [KEY=VALUE...]: the settings apply to an app or deployment only
  local kind="$1" name="$2" c="$3" img="$4"
  local c_args=() env_args=()
  shift 4
  case "$kind" in
    app)
      [[ -n "$c" ]] && c_args=(--container-name "$c")
      [[ "$#" -eq 0 ]] || env_args=(--set-env-vars "$@")
      az_retry containerapp update -g "$RG" -n "$name" --image "$img" "${c_args[@]}" "${env_args[@]}" -o none
      ;;
    job)
      [[ -n "$c" ]] && c_args=(--container-name "$c")
      az_retry containerapp job update -g "$RG" -n "$name" --image "$img" "${c_args[@]}" -o none
      ;;
    deploy)
      [[ "$#" -eq 0 ]] || kubectl -n "$K8S_NAMESPACE" set env "deployment/${name}" "$@" >/dev/null || return 1
      kubectl -n "$K8S_NAMESPACE" set image "deployment/${name}" "${c}=${img}" >/dev/null
      ;;
    cronjob) kubectl -n "$K8S_NAMESPACE" set image "cronjob/${name}" "${c}=${img}" >/dev/null ;;
    *) echo "ERROR: unknown workload kind '${kind}'" >&2; return 1 ;;
  esac
}

verify_workload_readback() {
  # verify_workload_readback <kind> <name> <expected-image> [component-label]
  local kind="$1" app="$2" expected_img="$3" comp="${4:-$2}"
  case "$kind" in
    app)
      local max_attempts="${FDAI_ACA_READBACK_MAX_ATTEMPTS:-36}"
      local sleep_secs="${FDAI_ACA_READBACK_INTERVAL_SECS:-5}"
      local attempt obs prov latest_rev ready_rev img_ok traffic_ok rev_obs rev_prov rev_run rev_err
      prov=""; latest_rev=""; ready_rev=""; img_ok="no"; traffic_ok="no"
      for attempt in $(seq 1 "$max_attempts"); do
        obs="$(az containerapp show -g "$RG" -n "$app" --query properties -o json 2>/dev/null || true)"
        # Ready when provisioning succeeded, the latest revision is the ready one, it runs the
        # expected image, and ingress traffic (if any) sends 100% to the latest revision.
        if [[ -n "$obs" ]] && jq -e --arg img "$expected_img" '
          .provisioningState == "Succeeded"
          and (.latestReadyRevisionName | type == "string" and length > 0)
          and (.latestRevisionName == .latestReadyRevisionName)
          and any(.template.containers[]?; .image == $img)
          and (
            (.latestRevisionName) as $latest
            | ((.configuration.ingress.traffic // []) as $t
               | ($t | length) == 0
                 or ([$t[] | select(((.latestRevision // false) == true) or (.revisionName == $latest)) | (.weight // 0)] | add // 0) == 100)
          )
        ' <<<"$obs" >/dev/null 2>&1; then
          return 0
        fi

        prov="$(jq -r '.provisioningState // ""' <<<"$obs" 2>/dev/null || true)"
        latest_rev="$(jq -r '.latestRevisionName // ""' <<<"$obs" 2>/dev/null || true)"
        ready_rev="$(jq -r '.latestReadyRevisionName // ""' <<<"$obs" 2>/dev/null || true)"
        img_ok="$(jq -r --arg img "$expected_img" 'if any(.template.containers[]?; .image == $img) then "yes" else "no" end' <<<"$obs" 2>/dev/null || echo "no")"
        traffic_ok="$(jq -r '(.latestRevisionName) as $l | if ((.configuration.ingress.traffic // []) | length) == 0 or ([(.configuration.ingress.traffic // [])[] | select(((.latestRevision // false) == true) or (.revisionName == $l)) | (.weight // 0)] | add // 0) == 100 then "yes" else "no" end' <<<"$obs" 2>/dev/null || echo "no")"

        if [[ "$prov" == "Failed" || "$prov" == "Canceled" ]]; then
          # Azure keeps no reason here. Without a new revision it refused the image itself.
          [[ "$prov" != "Failed" || " ${T_PREV_REV[*]} " != *" ${latest_rev:-none} "* ]] || print_refused_pull "unable to pull image"
          echo "ERROR: ACA app '${app}' entered provisioningState=${prov} during rollout (latest=${latest_rev:-none}, ready=${ready_rev:-none})." >&2
          return 1
        fi

        if [[ -n "$latest_rev" && "$latest_rev" != "$ready_rev" ]]; then
          rev_obs="$(az containerapp revision show -g "$RG" -n "$app" --revision "$latest_rev" --query properties -o json 2>/dev/null || true)"
          rev_prov="$(jq -r '.provisioningState // ""' <<<"$rev_obs" 2>/dev/null || true)"
          rev_run="$(jq -r '.runningState // ""' <<<"$rev_obs" 2>/dev/null || true)"
          rev_err="$(jq -r '.provisioningError // .runningStateDetails // ""' <<<"$rev_obs" 2>/dev/null || true)"
          if [[ "$rev_prov" == "Failed" || "$rev_run" == "Failed" ]]; then
            echo "ERROR: ACA revision '${latest_rev}' failed for ${comp} (${app}): provisioning=${rev_prov}, running=${rev_run}${rev_err:+, detail=${rev_err}}." >&2
            return 1
          fi
        fi

        if [[ "$attempt" -lt "$max_attempts" ]]; then
          if [[ "$attempt" -eq 1 || $((attempt % 3)) -eq 0 ]]; then
            echo "[update-console-azure] Waiting for ACA revision readiness on ${comp} (${app}): provisioning=${prov:-unknown}, latest=${latest_rev:-none}, ready=${ready_rev:-none}, image_matched=${img_ok}, traffic_on_latest=${traffic_ok} (${attempt}/${max_attempts})..."
          fi
          sleep "$sleep_secs"
        fi
      done
      echo "ERROR: ACA readback timed out for ${comp} (${app}) after ${max_attempts} checks (provisioning=${prov:-unknown}, latest=${latest_rev:-none}, ready=${ready_rev:-none}, image_matched=${img_ok}, traffic_on_latest=${traffic_ok})." >&2
      return 1
      ;;
    job)
      local max_attempts="${FDAI_ACA_READBACK_MAX_ATTEMPTS:-36}" attempt obs
      for attempt in $(seq 1 "$max_attempts"); do
        obs="$(az containerapp job show -g "$RG" -n "$app" --query properties -o json 2>/dev/null || true)"
        if [[ -n "$obs" ]] && jq -e --arg img "$expected_img" '
          .provisioningState == "Succeeded" and any(.template.containers[]?; .image == $img)
        ' <<<"$obs" >/dev/null 2>&1; then
          return 0
        fi
        [[ "$attempt" -lt "$max_attempts" ]] && sleep "${FDAI_ACA_READBACK_INTERVAL_SECS:-5}"
      done
      echo "ERROR: ACA job readback failed for ${comp} (${app}) (expected image ${expected_img})." >&2
      return 1
      ;;
    deploy)
      kubectl -n "$K8S_NAMESPACE" rollout status "deployment/${app}" --timeout=240s >/dev/null 2>&1 || return 1
      local obs
      obs="$(kubectl -n "$K8S_NAMESPACE" get "deployment/${app}" -o json 2>/dev/null || true)"
      jq -e --arg img "$expected_img" '
        .status.observedGeneration == .metadata.generation
        and (
          ((.spec.replicas // 1) == 0)
          or ((.status.availableReplicas // 0) > 0 and (.status.availableReplicas // 0) == (.spec.replicas // 1))
        )
        and any(.spec.template.spec.containers[]?; .image == $img)
      ' <<<"$obs" >/dev/null 2>&1
      ;;
    cronjob)
      local obs
      obs="$(kubectl -n "$K8S_NAMESPACE" get "cronjob/${app}" -o json 2>/dev/null || true)"
      jq -e --arg img "$expected_img" 'any(.spec.jobTemplate.spec.template.spec.containers[]?; .image == $img)' <<<"$obs" >/dev/null 2>&1
      ;;
    *) return 1 ;;
  esac
}

verify_revision_traffic() {
  # verify_revision_traffic <app> <revision> : revision active/healthy and 100% ingress traffic
  local app="$1" rev="$2" obs rev_obs
  rev_obs="$(az containerapp revision show -g "$RG" -n "$app" --revision "$rev" --query properties -o json 2>/dev/null || true)"
  if ! jq -e '(.active == true) and ((.runningState // "") != "Failed") and ((.provisioningState // "") != "Failed")' <<<"$rev_obs" >/dev/null 2>&1; then
    echo "ERROR: revision '${rev}' of '${app}' is not active/healthy after rollback." >&2
    return 1
  fi
  obs="$(az containerapp show -g "$RG" -n "$app" --query properties -o json 2>/dev/null || true)"
  if ! jq -e --arg r "$rev" '((.configuration.ingress // null) == null) or any(.configuration.ingress.traffic[]?; .revisionName == $r and (.weight // 0) == 100)' <<<"$obs" >/dev/null 2>&1; then
    echo "ERROR: ingress traffic of '${app}' does not send 100% to revision '${rev}' after rollback." >&2
    return 1
  fi
}

# app_never_changed <app> <revision> <image>: Azure refused the last change before it made a revision, so the
# revision from before this run still runs with its image. A change that is still in progress does not count.
app_never_changed() {
  local app="$1" rev="$2" img="$3" obs="" _
  [[ -n "$rev" ]] || return 1
  # Azure can report the error a little before the app leaves its change.
  for _ in $(seq 1 24); do
    obs="$(az containerapp show -g "$RG" -n "$app" --query properties -o json 2>/dev/null)" || obs=""
    jq -e '.provisioningState | . == "Failed" or . == "Canceled" or . == "Succeeded"' <<<"${obs:-null}" >/dev/null 2>&1 && break
    sleep "${FDAI_ACA_READBACK_INTERVAL_SECS:-5}"
  done
  jq -e --arg r "$rev" '(.provisioningState | . == "Failed" or . == "Canceled" or . == "Succeeded")
    and .latestRevisionName == $r and .latestReadyRevisionName == $r and ((.runningStatus // "Running") == "Running")' <<<"$obs" >/dev/null 2>&1 || return 1
  # The app itself already names the refused image, so only the revision tells what runs.
  obs="$(az containerapp revision show -g "$RG" -n "$app" --revision "$rev" --query properties -o json 2>/dev/null)" || return 1
  jq -e --arg i "$img" '.active == true and ((.runningState // "") | . != "Failed" and . != "Degraded" and . != "Stopped")
    and any(.template.containers[]?; .image == $i)' <<<"$obs" >/dev/null 2>&1
}

# apps_with_running_images <containerapp list JSON>: after a refused change an app names the image that never
# started. Such an app gets the containers of its ready revision, or the next update would take it for updated.
apps_with_running_images() {
  local apps="$1" name rev containers
  while IFS=$'\t' read -r name rev; do
    [[ -n "$name" && -n "$rev" ]] || continue
    containers="$(az containerapp revision show -g "$RG" -n "$name" --revision "$rev" --query properties.template.containers -o json 2>/dev/null </dev/null)" || return 1
    apps="$(jq -c --arg n "$name" --argjson c "${containers:-null}" 'if ($c | type) == "array" and ($c | length) > 0
      then map(if .name == $n then .properties.template.containers = $c else . end) else error("no containers") end' <<<"$apps" 2>/dev/null)" || return 1
  done < <(jq -r '.[] | select(.properties.provisioningState == "Failed") | [.name, .properties.latestReadyRevisionName // ""] | @tsv' <<<"$apps")
  printf '%s' "$apps"
}

rollback_entry() {
  # rollback_entry <index>: restore the snapshot image/revision and verify it (no failure masking)
  local i="$1"
  local comp="${T_COMP[$i]}" kind="${T_KIND[$i]}" name="${T_NAME[$i]}" c="${T_CONTAINER[$i]}"
  local prev_img="${T_CUR_IMG[$i]}" prev_rev="${T_PREV_REV[$i]}" mode="${T_MODE[$i]}"
  echo "[update-console-azure] ROLLBACK: ${comp} (${name}) -> ${prev_img}" >&2
  if [[ -z "$prev_img" ]]; then
    echo "ERROR: snapshot has no previous image for ${comp} (${name})." >&2
    return 1
  fi
  if [[ "$kind" == "app" && "${mode,,}" == "multiple" && -n "$prev_rev" ]]; then
    # Multiple-revision mode: re-activate the previous revision and shift traffic back to it.
    az_retry containerapp revision activate -g "$RG" -n "$name" --revision "$prev_rev" -o none >&2 || return 1
    local ingress_json
    ingress_json="$(az_read containerapp show -g "$RG" -n "$name" --query properties.configuration.ingress -o json)" || return 1
    if [[ -n "${ingress_json// /}" && "$ingress_json" != "null" ]]; then
      az containerapp ingress traffic set -g "$RG" -n "$name" --revision-weight "${prev_rev}=100" -o none >&2 || return 1
    fi
    verify_revision_traffic "$name" "$prev_rev" || return 1
    return 0
  fi
  # The Console offers the Core image for new AKS observers, so it goes back together with the Core.
  local -a prev_env=()
  local k
  if [[ "$comp" == "console-v1" ]]; then
    for k in "${!T_COMP[@]}"; do
      [[ "${T_COMP[$k]}" == "core-control-plane" ]] || continue
      [[ "${T_CUR_IMG[$k]}" != *@sha256:* ]] || prev_env=("FDAI_CORE_IMAGE=${T_CUR_IMG[$k]}")
      break # the main workload of a component comes first
    done
  fi
  # Sending the old image to an app that never changed would fail for the same reason, for example a blocked
  # sign-in address, and report a failed restore of a healthy app after a second long wait.
  if [[ "$kind" == "app" && "${AUTOMATIC_ROLLBACK:-0}" -eq 1 ]] && app_never_changed "$name" "$prev_rev" "$prev_img"; then
    echo "[update-console-azure] ROLLBACK: ${comp} (${name}) never left revision ${prev_rev} with ${prev_img}; nothing to restore." >&2
    return 0
  fi
  # Single-revision mode / AKS / jobs: pin the previous image back and verify readback.
  set_workload_image "$kind" "$name" "$c" "$prev_img" "${prev_env[@]}" >&2 || return 1
  verify_workload_readback "$kind" "$name" "$prev_img" "$comp" || return 1
}

perform_rollback() {
  # perform_rollback <index>... (applied in reverse order); returns 1 when any entry is unverified
  local -a idxs=("$@")
  local k failed=()
  for (( k=${#idxs[@]}-1; k>=0; k-- )); do
    if ! rollback_entry "${idxs[$k]}"; then
      failed+=("${T_COMP[${idxs[$k]}]}(${T_NAME[${idxs[$k]}]})")
    fi
  done
  if [[ "${#failed[@]}" -gt 0 ]]; then
    echo "ERROR: ROLLBACK verification failed for: ${failed[*]} (manual intervention required)." >&2
    return 1
  fi
  echo "[update-console-azure] ROLLBACK completed and verified." >&2
}

# A stopped cluster has no reachable API server, so say how to start it instead of failing discovery.
require_aks_running() {
  local cluster="$1" power
  power="$(az aks show -g "$RG" -n "$cluster" --query powerState.code -o tsv 2>/dev/null || true)"
  [[ "$power" == "Stopped" ]] || return 0
  echo "ERROR: AKS cluster '${cluster}' is stopped, so FDAI is not running and cannot be updated. Nothing was changed." >&2
  echo "       Start it, then run this command again:" >&2
  echo "       az aks start --resource-group \"${RG}\" --name \"${cluster}\" --subscription \"${SUB_ID}\"" >&2
  exit 2
}

run_rollback_mode() {
  local snap="$ROLLBACK_SNAPSHOT"
  if ! jq -e '.schema == "fdai.update-snapshot.v1" and (.entries | type == "array")' "$snap" >/dev/null 2>&1; then
    echo "ERROR: '${snap}' is not an FDAI update snapshot (fdai.update-snapshot.v1)." >&2
    exit 2
  fi
  local snap_rg snap_sub
  snap_rg="$(jq -r '.resource_group // ""' "$snap")"
  snap_sub="$(jq -r '.subscription_id // ""' "$snap")"
  if [[ "${snap_rg,,}" != "${RG,,}" || ( -n "$snap_sub" && "${snap_sub,,}" != "${SUB_ID,,}" ) ]]; then
    echo "ERROR: snapshot targets '${snap_rg}' (subscription ${snap_sub:-?}), not '${RG}' (${SUB_ID})." >&2
    exit 2
  fi
  RUNTIME="$(jq -r '.runtime' "$snap")"
  K8S_NAMESPACE="$(jq -r '.namespace // "fdai"' "$snap")"
  if [[ "$RUNTIME" == "aks" ]]; then
    local cluster
    cluster="$(jq -r '.aks_cluster // ""' "$snap")"
    command -v kubectl >/dev/null 2>&1 || { echo "ERROR: kubectl is required for AKS rollback." >&2; exit 2; }
    require_aks_running "$cluster"
    az aks get-credentials -g "$RG" -n "$cluster" --overwrite-existing >/dev/null
  fi
  local n i
  n="$(jq '.entries | length' "$snap")"
  for (( i=0; i<n; i++ )); do
    add_target \
      "$(jq -r --argjson i "$i" '.entries[$i].component' "$snap")" \
      "$(jq -r --argjson i "$i" '.entries[$i].kind' "$snap")" \
      "$(jq -r --argjson i "$i" '.entries[$i].name' "$snap")" \
      "$(jq -r --argjson i "$i" '.entries[$i].container // ""' "$snap")" \
      "$(jq -r --argjson i "$i" '.entries[$i].image // ""' "$snap")" \
      "$(jq -r --argjson i "$i" '.entries[$i].revision // ""' "$snap")" \
      "$(jq -r --argjson i "$i" '.entries[$i].revisions_mode // "Single"' "$snap")"
  done
  echo "[update-console-azure] ROLLBACK plan from snapshot ${snap} (release before $(jq -r '.target_release // "?"' "$snap")):"
  echo "  Resource Group   : ${RG} (${RUNTIME^^})"
  if [[ "$RETURN_UNDO" -eq 0 ]]; then
    [[ -z "$(jq -r '.from_release // empty' "$snap")" ]] || echo "  Target Release   : $(jq -r .from_release "$snap")"
    for (( i=0; i<n; i++ )); do
      printf '  %-20s [UPDATE]\n    workload : %s\n' "${T_COMP[$i]}" "${T_NAME[$i]}"
      echo "    version  : $(jq -r '.target_release // "unknown"' "$snap") -> $(jq -r '.from_release // "unknown" | if . == "" then "unknown" else . end' "$snap")"
      echo "    current  : $(jq -r --argjson i "$i" '.entries[$i].target_image // ""' "$snap")"
      echo "    target   : ${T_CUR_IMG[$i]}${T_PREV_REV[$i]:+ (revision ${T_PREV_REV[$i]})}"
    done
  fi
  local pitr
  pitr="$(jq -r '.pitr_restore_point // ""' "$snap")"
  if [[ $((RETURN_DATA + RETURN_UNDO)) -gt 0 ]]; then
    load_return_settings "$snap"
  elif [[ -n "$pitr" ]]; then
    echo "  NOTE: only the apps go back. Every stored record stays, and the earlier version works with the database as it is. To take the stored data back to ${pitr} as well, add --return-data (with --dry-run it shows what would be missing)."
  fi
  if [[ "$DRY_RUN" -eq 1 ]]; then
    if [[ "$RETURN_DATA" -eq 1 ]]; then
      update_stage database
      return_check "$snap"
      update_stage ""
    fi
    echo "[update-console-azure] DRY-RUN rollback complete. No Azure resources were modified."
    exit 0
  fi
  if [[ "$AUTO_YES" -ne 1 ]]; then
    if [[ -t 0 ]]; then
      local confirm
      printf 'Roll back %s to the snapshot above? [y/N]: ' "$RG"
      read -r confirm
      [[ "${confirm,,}" =~ ^(y|yes)$ ]] || { echo "[update-console-azure] Aborted by user."; exit 0; }
    else
      echo "ERROR: non-interactive shell requires --yes to apply a rollback." >&2
      exit 2
    fi
  fi
  if [[ "$RETURN_UNDO" -eq 1 ]]; then
    update_stage database
    return_data "$snap"
    update_stage ""
    snapshot_note "$snap" went_back apps
    echo "[update-console-azure] READY: ${RG} (${RUNTIME^^}) uses its later data again. The apps were not changed."
    exit 0
  fi
  update_stage rollout
  local all=()
  for (( i=0; i<n; i++ )); do all+=("$i"); done
  if ! perform_rollback "${all[@]}"; then
    exit "$EXIT_ROLLBACK_UNVERIFIED"
  fi
  snapshot_note "$snap" went_back apps
  # The earlier version works with the newer database, so a return that stops here leaves a working installation.
  if [[ "$RETURN_DATA" -eq 1 ]]; then
    update_stage database
    return_data "$snap"
    snapshot_note "$snap" went_back data
  fi
  update_stage ""
  # The older images are now what FDAI left behind, not a change made by hand.
  local ns=""
  [[ "$RUNTIME" != "aks" ]] || ns="$K8S_NAMESPACE"
  fdai_baseline_record update-console-azure "$SUB_ID" "$RG" "rollback" "" "$ns" "${T_NAME[*]}"
  echo "[update-console-azure] READY: rolled back ${RG} (${RUNTIME^^}) from snapshot ${snap}."
  exit 0
}

if [[ -n "$ROLLBACK_SNAPSHOT" ]]; then
  run_rollback_mode
fi

update_stage inspect
echo "[update-console-azure] Inspecting existing installation in resource group '${RG}' (subscription=${SUB_ID})..."

declare -A APP_NAMES=()
declare -A APP_CONTAINER_NAMES=()
declare -A CURRENT_IMAGES=()
declare -A CURRENT_DIGESTS=()
declare -A CURRENT_VERSIONS=()
declare -A PREV_REVISIONS=()
declare -A APP_REVISION_MODES=()
ACA_APPS_JSON="[]"
LIFECYCLE_AGENT_DETECTED=0
ACA_ENV_ID=""
ACA_ENV_INTERNAL="false"
ACA_REGION=""
ACA_UAMI_MIGRATE=""
CONSOLE_FQDN=""
CONSOLE_INGRESS_EXTERNAL="true"
CONSOLE_INGRESS_IP_RESTRICTED=0
CONSOLE_ALLOWED_IP_CIDRS=""
CONSOLE_CUSTOM_DOMAINS=""
CONSOLE_AUTH_ENABLED=0
AUTH_APP_ID=""
AUTH_TENANT_ID=""
AUTH_SECRET_NAME="microsoft-provider-authentication-secret"
AUTH_OBJ_ID=""
AUTH_SECRET_NEEDS_REPAIR=0
AUTH_APP_NEEDS_PATCH=0
AUTH_CONFIG_NEEDS_REPAIR=0
AUTH_CONFIG_JSON=""
AUTH_DRIFT_REASONS=()
AUTH_WARNINGS=()
AUTH_APP_WARNING=""
AUTH_SECRET_WARNING=""
AUTH_OWNER_HANDOFF_CLI=""
OPENAI_GRANTS=()
OPENAI_WARNINGS=()
OPENAI_VERIFIED=0
TARGET_ACR_NAME=""
TARGET_ACR_RG=""
TARGET_ACR_LOGIN=""
TARGET_ACR_PUBLIC_ACCESS=""

discover_aca() {
  local apps_json _lrc=0
  apps_json="$(az_read containerapp list -g "$RG" -o json)" || _lrc=$?
  if [[ "$_lrc" -eq 1 ]]; then
    echo "ERROR: could not list Container Apps in '${RG}' (read failure; refusing to guess the runtime)." >&2
    exit 1
  fi
  [[ -n "${apps_json// /}" ]] || apps_json='[]'
  apps_json="$(apps_with_running_images "$apps_json")" || {
    echo "ERROR: Azure refused the last change of an app in '${RG}', and the image that runs could not be read. Nothing was changed; try again." >&2
    exit 1
  }
  ACA_APPS_JSON="$apps_json"
  local count
  count="$(jq -r 'length' <<<"$apps_json")"
  [[ "${count:-0}" -gt 0 ]] || return 1

  ACA_REGION="$(jq -r '.[0].location // empty' <<<"$apps_json")"
  ACA_ENV_ID="$(jq -r '.[0].properties.environmentId // empty' <<<"$apps_json")"
  if [[ -n "$ACA_ENV_ID" ]]; then
    local env_int
    env_int="$(az_read containerapp env show --ids "$ACA_ENV_ID" --query properties.vnetConfiguration.internal -o tsv)" || {
      echo "ERROR: could not read Container Apps environment '${ACA_ENV_ID##*/}' (needed to decide private vs public health checks)." >&2
      exit 1
    }
    if [[ "${env_int,,}" == "true" ]]; then
      ACA_ENV_INTERNAL="true"
    fi
  fi

  local agent_found
  agent_found="$(jq -r '[.[] | select((.name | test("lifecycle-agent"; "i")) or any(.properties.template.containers[]?; (.image // "") | test("fdai-lifecycle-agent"; "i")))] | length' <<<"$apps_json")"
  if [[ "${agent_found:-0}" -gt 0 ]]; then
    LIFECYCLE_AGENT_DETECTED=1
  fi

  local comp override_name matched_name
  for comp in "${ALL_COMPONENTS[@]}"; do
    override_name=""
    case "$comp" in
      console-v1) override_name="$CA_CONSOLE_OVERRIDE" ;;
      operator-service) override_name="$CA_OPERATOR_OVERRIDE" ;;
      core-control-plane) override_name="$CA_CORE_OVERRIDE" ;;
    esac
    if [[ -n "$override_name" ]]; then
      matched_name="$(jq -r --arg n "$override_name" '.[] | select(.name == $n) | .name' <<<"$apps_json" | head -n 1)"
    else
      local img_pat name_pat
      case "$comp" in
        console-v1) img_pat="fdai-console-v1|console-v1|fdai-console-v4"; name_pat="console|web" ;;
        operator-service) img_pat="fdai-operator-service|operator-service"; name_pat="operator|ops" ;;
        core-control-plane) img_pat="fdai-core-control-plane|core-control-plane"; name_pat="core" ;;
      esac
      matched_name="$(jq -r --arg ip "$img_pat" --arg np "$name_pat" '
        ( [.[] | select(any(.properties.template.containers[]?; (.image // "") | test($ip; "i")))] | .[0].name )
        // ( [.[] | select(.name | test($np; "i"))] | .[0].name )
        // empty
      ' <<<"$apps_json")"
    fi
    if [[ -n "$matched_name" ]]; then
      APP_NAMES["$comp"]="$matched_name"
      APP_CONTAINER_NAMES["$comp"]="$(jq -r --arg n "$matched_name" '.[] | select(.name == $n) | .properties.template.containers[0].name // empty' <<<"$apps_json")"
      CURRENT_IMAGES["$comp"]="$(jq -r --arg n "$matched_name" '.[] | select(.name == $n) | .properties.template.containers[0].image // empty' <<<"$apps_json")"
      PREV_REVISIONS["$comp"]="$(jq -r --arg n "$matched_name" '.[] | select(.name == $n) | .properties.latestReadyRevisionName // .properties.latestRevisionName // empty' <<<"$apps_json")"
      APP_REVISION_MODES["$comp"]="$(jq -r --arg n "$matched_name" '.[] | select(.name == $n) | .properties.configuration.activeRevisionsMode // "Single"' <<<"$apps_json")"
      if [[ "$comp" == "console-v1" ]]; then
        CONSOLE_FQDN="$(jq -r --arg n "$matched_name" '.[] | select(.name == $n) | .properties.configuration.ingress.fqdn // empty' <<<"$apps_json")"
        CONSOLE_INGRESS_EXTERNAL="$(jq -r --arg n "$matched_name" '.[] | select(.name == $n) | if .properties.configuration.ingress.external == false then "false" else "true" end' <<<"$apps_json")"
        local _ip_rule_cnt
        _ip_rule_cnt="$(jq -r --arg n "$matched_name" '.[] | select(.name == $n) | (.properties.configuration.ingress.ipSecurityRestrictions // []) | length' <<<"$apps_json" 2>/dev/null || echo 0)"
        if [[ "${_ip_rule_cnt:-0}" -gt 0 ]]; then
          CONSOLE_INGRESS_IP_RESTRICTED=1
          CONSOLE_ALLOWED_IP_CIDRS="$(jq -r --arg n "$matched_name" '
            .[] | select(.name == $n)
            | [(.properties.configuration.ingress.ipSecurityRestrictions // [])[] | select((.action // "Allow") == "Allow") | .ipAddressRange // empty]
            | join(",")
          ' <<<"$apps_json" 2>/dev/null || true)"
        fi
        CONSOLE_CUSTOM_DOMAINS="$(jq -r --arg n "$matched_name" '
          .[] | select(.name == $n)
          | [(.properties.configuration.ingress.customDomains // [])[] | select((.bindingType // "") != "Disabled") | .name // empty]
          | join(",")
        ' <<<"$apps_json" 2>/dev/null || true)"
        ACA_UAMI_MIGRATE="$(jq -r --arg n "$matched_name" '
          .[] | select(.name == $n)
          | ([.properties.configuration.registries[]? | select((.identity // "") != "" and .identity != "system") | .identity][0])
            // ((.identity.userAssignedIdentities // {} | keys[0]))
            // empty
        ' <<<"$apps_json")"
      fi
      if [[ -z "$ACA_UAMI_MIGRATE" && "$comp" == "core-control-plane" ]]; then
        ACA_UAMI_MIGRATE="$(jq -r --arg n "$matched_name" '
          .[] | select(.name == $n)
          | ([.properties.configuration.registries[]? | select((.identity // "") != "" and .identity != "system") | .identity][0])
            // ((.identity.userAssignedIdentities // {} | keys[0]))
            // empty
        ' <<<"$apps_json")"
      fi
    fi
  done

  # Ensure every requested component was discovered
  for comp in "${SELECTED_COMPONENTS[@]}"; do
    if [[ -z "${APP_NAMES[$comp]:-}" ]]; then
      return 1
    fi
  done
  return 0
}

discover_aks() {
  command -v kubectl >/dev/null 2>&1 || return 1
  local aks_name="$AKS_CLUSTER_OVERRIDE"
  if [[ -z "$aks_name" ]]; then
    aks_name="$(az aks list -g "$RG" --query '[0].name' -o tsv 2>/dev/null || true)"
  fi
  [[ -n "$aks_name" ]] || return 1
  AKS_CLUSTER="$aks_name"
  require_aks_running "$AKS_CLUSTER"
  az aks get-credentials -g "$RG" -n "$AKS_CLUSTER" --overwrite-existing >/dev/null 2>&1 || return 1

  if kubectl -n "$K8S_NAMESPACE" get deployment fdai-lifecycle-agent >/dev/null 2>&1; then
    LIFECYCLE_AGENT_DETECTED=1
  fi

  local comp deploy_name img
  for comp in "${ALL_COMPONENTS[@]}"; do
    deploy_name="fdai-${comp}"
    if kubectl -n "$K8S_NAMESPACE" get deployment "$deploy_name" >/dev/null 2>&1; then
      img="$(kubectl -n "$K8S_NAMESPACE" get deployment "$deploy_name" -o jsonpath='{.spec.template.spec.containers[0].image}' 2>/dev/null || true)"
      APP_NAMES["$comp"]="$deploy_name"
      CURRENT_IMAGES["$comp"]="$img"
      PREV_REVISIONS["$comp"]="$(kubectl -n "$K8S_NAMESPACE" get deployment "$deploy_name" -o jsonpath='{.metadata.annotations.deployment\.kubernetes\.io/revision}' 2>/dev/null || true)"
    fi
  done

  for comp in "${SELECTED_COMPONENTS[@]}"; do
    if [[ -z "${APP_NAMES[$comp]:-}" ]]; then
      return 1
    fi
  done
  return 0
}

# The image of a PostgreSQL that runs next to the Console, or nothing.
installed_database_image() {
  if [[ "$RUNTIME" == "aca" ]]; then
    jq -r '[.[].properties.template.containers[]?.image // "" | select(test("/fdai-pgvector[:@]"))][0] // empty' <<<"$ACA_APPS_JSON"
  else
    kubectl -n "$K8S_NAMESPACE" get statefulset fdai-postgres -o jsonpath='{.spec.template.spec.containers[0].image}' 2>/dev/null || true
  fi
}

if [[ "$RUNTIME" == "auto" ]]; then
  if discover_aca; then
    RUNTIME="aca"
  elif discover_aks; then
    RUNTIME="aks"
  else
    echo "ERROR: could not discover an existing FDAI Console ACA or AKS deployment in resource group '${RG}'." >&2
    exit 1
  fi
elif [[ "$RUNTIME" == "aca" ]]; then
  discover_aca || { echo "ERROR: failed to discover ACA Console workloads in '${RG}'." >&2; exit 1; }
elif [[ "$RUNTIME" == "aks" ]]; then
  discover_aks || { echo "ERROR: failed to discover AKS Console workloads in '${RG}' (namespace=${K8S_NAMESPACE})." >&2; exit 1; }
fi

if [[ "$RESTORE_DRILL" == plan ]]; then drill_plan; exit 0; fi

if [[ "$LIFECYCLE_AGENT_DETECTED" -eq 1 && "$OVERRIDE_LIFECYCLE_AGENT" -ne 1 && -z "$RESTORE_DRILL" ]]; then
  echo "ERROR: Lifecycle Agent detected in '${RG}'. Manual updates may be overwritten by Lifecycle Hub reconciliation." >&2
  echo "       Re-run with --override-lifecycle-agent to proceed anyway, or promote via Lifecycle Hub." >&2
  exit 3
fi

# Register the core/operator/console rollout targets, then every other FDAI workload/job built
# from a release image (enterprise executor/ingestion/doc-worker, lifecycle-agent, canary /
# cost-collector jobs) so no workload is left running an old image against a new schema.
declare -A KNOWN_TRIO_NAMES=()
for comp in "${ALL_COMPONENTS[@]}"; do
  [[ -n "${APP_NAMES[$comp]:-}" ]] && KNOWN_TRIO_NAMES["${APP_NAMES[$comp]}"]=1
done
for comp in "${SELECTED_COMPONENTS[@]}"; do
  if [[ "$RUNTIME" == "aca" ]]; then
    add_target "$comp" app "${APP_NAMES[$comp]}" "${APP_CONTAINER_NAMES[$comp]:-}" "${CURRENT_IMAGES[$comp]:-}" "${PREV_REVISIONS[$comp]:-}" "${APP_REVISION_MODES[$comp]:-Single}"
  else
    add_target "$comp" deploy "${APP_NAMES[$comp]}" "$(k8s_container_for_component "$comp")" "${CURRENT_IMAGES[$comp]:-}" "${PREV_REVISIONS[$comp]:-}" "Single"
  fi
done

# Unselected workloads that run release images (skew candidates): "component|kind|name|image"
UNSELECTED_RELEASE_WORKLOADS=()
for comp in "${ALL_COMPONENTS[@]}"; do
  if [[ "${COMP_SELECTED[$comp]:-0}" != "1" && -n "${APP_NAMES[$comp]:-}" ]]; then
    UNSELECTED_RELEASE_WORKLOADS+=("${comp}|workload|${APP_NAMES[$comp]}|${CURRENT_IMAGES[$comp]:-}")
  fi
done

register_extra_workload() {
  # register_extra_workload <kind> <name> <container> <image> <prev-rev> <mode>
  local kind="$1" name="$2" c="$3" img="$4" rev="$5" mode="$6" comp
  comp="$(component_for_image "$img" || true)"
  [[ -n "$comp" ]] || return 0
  if [[ "${COMP_SELECTED[$comp]:-0}" == "1" ]]; then
    add_target "$comp" "$kind" "$name" "$c" "$img" "$rev" "$mode"
  else
    UNSELECTED_RELEASE_WORKLOADS+=("${comp}|${kind}|${name}|${img}")
  fi
}

if [[ "$RUNTIME" == "aca" ]]; then
  while IFS=$'\x1f' read -r _n _c _img _rev _mode; do
    [[ -n "$_n" ]] || continue
    [[ "${KNOWN_TRIO_NAMES[$_n]:-0}" == "1" ]] && continue
    register_extra_workload app "$_n" "$_c" "$_img" "$_rev" "$_mode"
  done < <(jq -r '.[]? | .name as $n | (.properties.latestReadyRevisionName // .properties.latestRevisionName // "") as $r
      | (.properties.configuration.activeRevisionsMode // "Single") as $m
      | .properties.template.containers[]? | [$n, (.name // ""), (.image // ""), $r, $m] | join("\u001f")' <<<"${ACA_APPS_JSON:-[]}")
  _jobs_rc=0
  ACA_JOBS_JSON="$(az_read containerapp job list -g "$RG" -o json)" || _jobs_rc=$?
  if [[ "$_jobs_rc" -eq 3 || -z "${ACA_JOBS_JSON// /}" ]]; then
    ACA_JOBS_JSON="[]"
  elif [[ "$_jobs_rc" -ne 0 ]]; then
    echo "ERROR: could not list Container Apps Jobs in '${RG}' (refusing to leave jobs on old images)." >&2
    exit 1
  fi
  while IFS=$'\x1f' read -r _n _c _img; do
    [[ -n "$_n" ]] || continue
    [[ "$_n" == "caj-fdai-update-migrate" ]] && continue
    register_extra_workload job "$_n" "$_c" "$_img" "" "Single"
  done < <(jq -r '.[]? | .name as $n | .properties.template.containers[]? | [$n, (.name // ""), (.image // "")] | join("\u001f")' <<<"$ACA_JOBS_JSON")
else
  _k8s_deploys="$(kubectl -n "$K8S_NAMESPACE" get deployments -o json 2>/dev/null || true)"
  [[ -n "${_k8s_deploys// /}" ]] || _k8s_deploys='{"items":[]}'
  while IFS=$'\x1f' read -r _n _c _img _rev; do
    [[ -n "$_n" ]] || continue
    [[ "${KNOWN_TRIO_NAMES[$_n]:-0}" == "1" ]] && continue
    register_extra_workload deploy "$_n" "$_c" "$_img" "$_rev" "Single"
  done < <(jq -r '.items[]? | .metadata.name as $n | (.metadata.annotations["deployment.kubernetes.io/revision"] // "") as $r
      | .spec.template.spec.containers[]? | [$n, .name, .image, $r] | join("\u001f")' <<<"$_k8s_deploys")
  _k8s_cron="$(kubectl -n "$K8S_NAMESPACE" get cronjobs -o json 2>/dev/null || true)"
  [[ -n "${_k8s_cron// /}" ]] || _k8s_cron='{"items":[]}'
  while IFS=$'\x1f' read -r _n _c _img; do
    [[ -n "$_n" ]] || continue
    register_extra_workload cronjob "$_n" "$_c" "$_img" "" "Single"
  done < <(jq -r '.items[]? | .metadata.name as $n | .spec.jobTemplate.spec.template.spec.containers[]? | [$n, .name, .image] | join("\u001f")' <<<"$_k8s_cron")
fi

if [[ "${#T_COMP[@]}" -eq 0 ]]; then
  echo "ERROR: --only '${ONLY_RAW}' did not match any discovered workload in '${RG}'." >&2
  exit 2
fi

console_is_stopped() {
  [[ "$RUNTIME" == "aca" ]] && jq -e --arg name "${APP_NAMES[console-v1]:-}" \
    'any(.[]?; .name == $name and .properties.runningStatus == "Stopped")' <<<"${ACA_APPS_JSON:-[]}" >/dev/null 2>&1
}
status_source() { STATUS_SOURCE=("$SUB_ID" "$RG" "$RUNTIME" "${APP_NAMES[console-v1]:-}" "$ACA_ENV_ID" "$K8S_NAMESPACE"); }

# The choice comes first: the request for the release list already carries the status code of the installation.
fdai_installation_report_resolve update-console-azure "$HUB_URL" "$RG"
status_source
fdai_installation_status_start "${STATUS_SOURCE[@]}"
[[ -z "$_FDAI_INSTALLATION_STATUS_FILE" ]] || TEMP_FILES+=("$_FDAI_INSTALLATION_STATUS_FILE")

# Extract current registry / digest / version metadata
DETECTED_CURRENT_REGISTRY=""
for comp in "${ALL_COMPONENTS[@]}"; do
  img="${CURRENT_IMAGES[$comp]:-}"
  CURRENT_DIGESTS["$comp"]="$(extract_image_digest "$img")"
  CURRENT_VERSIONS["$comp"]="$(extract_image_tag "$img")"
done
for _i in "${!T_COMP[@]}"; do
  if [[ -z "$DETECTED_CURRENT_REGISTRY" ]]; then
    DETECTED_CURRENT_REGISTRY="$(extract_image_registry "${T_CUR_IMG[$_i]}")"
  fi
done

# Discover target ACR in subscription (unless --direct-pull)
_ALL_ACRS_JSON=""
if [[ "$DIRECT_PULL" -eq 0 ]]; then
  _ALL_ACRS_JSON="$(az acr list -o json 2>/dev/null || echo '[]')"
  if ! jq -e 'type == "array"' <<<"$_ALL_ACRS_JSON" >/dev/null 2>&1; then
    _ALL_ACRS_JSON="[]"
  fi
fi
if [[ -n "$ACR_NAME_OVERRIDE" ]]; then
  TARGET_ACR_NAME="$ACR_NAME_OVERRIDE"
elif [[ "$DIRECT_PULL" -eq 0 ]]; then
  # 1. Prefer ACR matching the currently running container image registry
  if [[ "$DETECTED_CURRENT_REGISTRY" == *.azurecr.io ]]; then
    cand_acr="${DETECTED_CURRENT_REGISTRY%.azurecr.io}"
    cand_rg="$(jq -r --arg name "$cand_acr" '[.[] | select(.name == $name)][0].resourceGroup // empty' <<<"$_ALL_ACRS_JSON" 2>/dev/null || true)"
    if [[ -n "$cand_rg" ]]; then
      TARGET_ACR_NAME="$cand_acr"
      TARGET_ACR_RG="$cand_rg"
    fi
  fi
  # 2. Fallback to any ACR in the same RG
  if [[ -z "$TARGET_ACR_NAME" ]]; then
    TARGET_ACR_NAME="$(az acr list -g "$RG" --query '[0].name' -o tsv 2>/dev/null || true)"
    [[ -n "$TARGET_ACR_NAME" ]] && TARGET_ACR_RG="$RG"
  fi
fi

if [[ -n "$TARGET_ACR_NAME" && "$DIRECT_PULL" -eq 0 ]]; then
  if [[ -z "$TARGET_ACR_RG" ]]; then
    TARGET_ACR_RG="$(jq -r --arg name "$TARGET_ACR_NAME" '[.[] | select(.name == $name)][0].resourceGroup // empty' <<<"$_ALL_ACRS_JSON" 2>/dev/null || true)"
    TARGET_ACR_RG="${TARGET_ACR_RG:-$RG}"
  fi
  _acr_info="$(az acr show -g "$TARGET_ACR_RG" -n "$TARGET_ACR_NAME" -o json 2>/dev/null || true)"
  TARGET_ACR_LOGIN="$(jq -r '.loginServer // empty' <<<"$_acr_info")"
  TARGET_ACR_PUBLIC_ACCESS="$(jq -r '.publicNetworkAccess // "Enabled"' <<<"$_acr_info")"
fi

# ---------------------------------------------------------------------------
# Step 2: Query Release Hub (https://hub.msfdai.com) for latest eligible release
# ---------------------------------------------------------------------------
update_stage release
fdai_installation_status_query update-console-azure "$HUB_URL" "$SUB_ID" "$RG" "$(console_is_stopped && echo stopped)"
echo "[update-console-azure] Querying Release Hub catalog (${HUB_URL}, channel=${CHANNEL}, version=${TARGET_VERSION:-latest})..."

SOURCE_REGISTRY=""
RESOLVED_VERSION=""
SOURCE_COMMIT=""
SCHEMA_TARGET=""
SIGNATURE_VERIFIED=0
declare -A TARGET_DIGESTS=()
declare -A TARGET_REPOS=()

if [[ -z "$HUB_PUBLIC_KEY" && "$ALLOW_UNSIGNED" != "1" && "${HUB_URL,,}" == "$OFFICIAL_HUB_URL" ]]; then
  HUB_PUBLIC_KEY="$OFFICIAL_HUB_PUBLIC_KEY_B64"
fi
PUBKEY_B64="$(resolve_public_key_b64 "$HUB_PUBLIC_KEY")"
HELPER_BIN="${FDAI_ENROLLMENT_HELPER:-fdai-hub}"

if [[ -n "$PUBKEY_B64" ]] && command -v "$HELPER_BIN" >/dev/null 2>&1; then
  # Cryptographically verified Ed25519 path
  echo "[update-console-azure] Public key configured; verifying signed catalog via '${HELPER_BIN}'..."
  VERIFIED_JSON="$(FDAI_CUSTOMER_RELEASE_HUB_ORIGIN="$HUB_URL" \
    FDAI_INSTALLATION_STATUS_QUERY="$FDAI_INSTALLATION_STATUS_QUERY" \
    FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64="$PUBKEY_B64" \
    "$HELPER_BIN" verify-installation-release "$HUB_URL" "$CHANNEL" "$TARGET_VERSION")"
  RESOLVED_VERSION="$(jq -er '.release_version' <<<"$VERIFIED_JSON")"
  SOURCE_REGISTRY="$(jq -er '.registry' <<<"$VERIFIED_JSON")"
  SOURCE_COMMIT="$(jq -r '.source_commit // empty' <<<"$VERIFIED_JSON")"
  for comp in core-control-plane operator-service console-v1 pg-migrator isolated-executor document-ingestion-api document-processing-worker lifecycle-agent; do
    dg="$(jq -r --arg c "$comp" '.images[$c] // empty' <<<"$VERIFIED_JSON")"
    if [[ "$dg" =~ ^sha256:[0-9a-f]{64}$ ]]; then
      TARGET_DIGESTS["$comp"]="$dg"
      TARGET_REPOS["$comp"]="$(repo_for_component "$comp")"
    fi
  done
  SIGNATURE_VERIFIED=1
else
  if [[ "${ALLOW_UNSIGNED:-0}" != "1" ]]; then
    if [[ -n "$PUBKEY_B64" ]]; then
      echo "ERROR: a Release Hub public key is set, but '${HELPER_BIN}' is not installed on PATH to verify Ed25519 signatures (refusing unsigned catalog fallback; install '${HELPER_BIN}' or pass --allow-unsigned)." >&2
    else
      echo "ERROR: Release Hub Ed25519 public key is required for ${HUB_URL} (--hub-public-key or FDAI_CUSTOMER_RELEASE_PUBLIC_KEY_B64) to verify catalog signatures (fail-closed). Pass --allow-unsigned or set FDAI_ALLOW_UNSIGNED_UPDATE_CATALOG=1 to opt in to unverified catalog mode." >&2
    fi
    exit 2
  fi
  echo "[update-console-azure] WARNING: proceeding in unsigned catalog mode (--allow-unsigned / FDAI_ALLOW_UNSIGNED_UPDATE_CATALOG=1)." >&2
  EXPORT_TMP="$(mktemp /tmp/.fdai-update-export-XXXXXX.json)"
  TEMP_FILES+=("$EXPORT_TMP")
  fetch_export() {
    curl --proto '=https' --tlsv1.2 --http1.1 -fsSL --connect-timeout 15 --max-time 30 --retry 3 --retry-delay 2 \
      "${HUB_URL}/v1/catalog/export$1" -o "$EXPORT_TMP"
  }
  # The status code must not cost the list, for example at a proxy that refuses the longer address.
  if ! { [[ -n "$FDAI_INSTALLATION_STATUS_QUERY" ]] && fetch_export "?${FDAI_INSTALLATION_STATUS_QUERY}"; } && ! fetch_export ""; then
    echo "ERROR: failed to fetch Release Hub catalog from ${HUB_URL}/v1/catalog/export (refusing silent source fallback)." >&2
    exit 1
  fi

  EXPORT_EXPIRES="$(jq -r '.expires_at // empty' "$EXPORT_TMP" 2>/dev/null || true)"
  if [[ -z "$EXPORT_EXPIRES" || ! "$EXPORT_EXPIRES" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(\.[0-9]+)?Z$ ]]; then
    echo "ERROR: Release Hub catalog export is missing a valid UTC RFC3339 expires_at timestamp (got '${EXPORT_EXPIRES:-<empty>}')." >&2
    exit 1
  fi
  NOW_UTC="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  if [[ "$EXPORT_EXPIRES" < "$NOW_UTC" || "$EXPORT_EXPIRES" == "$NOW_UTC" ]]; then
    echo "ERROR: Release Hub catalog export has expired (expires_at=${EXPORT_EXPIRES}, now=${NOW_UTC})." >&2
    exit 1
  fi

  SEMVER_SORT='sort_by((.id // "") | ltrimstr("v") | ltrimstr("V") | split("-")[0] | split(".") | map(tonumber? // 0))'
  if [[ -n "$TARGET_VERSION" ]]; then
    SELECTED_ROW="$(jq -c --arg ver "$TARGET_VERSION" '
      [.releases[]? | select(.id == $ver and (.recalled_at // null) == null and (.published_at // null) != null)] | last // empty
    ' "$EXPORT_TMP")"
  elif [[ "${CHANNEL,,}" == "all" ]]; then
    SELECTED_ROW="$(jq -c --argjson allow_dev "$([[ "${ALLOW_DEV:-0}" == "1" ]] && echo true || echo false)" "
      (.channels.DEV // []) as \$dev_members
      | (.channels.RELEASE // []) as \$rel_members
      | (.channels.RELEASE_CANDIDATE // []) as \$rc_members
      | [.releases[]?
          | .id as \$rid
          | select(
              (.recalled_at // null) == null
              and (.published_at // null) != null
              and ((\$rid // \"\") | test(\"^[0-9]+\\\\.[0-9]+\\\\.[0-9]+\"))
              and (
                \$allow_dev
                or (
                  ((.channels // []) | map(select(. != \"DEV\")) | length) > 0
                  or ((\$rel_members | index(\$rid)) != null)
                  or ((\$rc_members | index(\$rid)) != null)
                  or (
                    ((.channels // []) | length) == 0
                    and ((\$dev_members | index(\$rid)) == null)
                  )
                )
              )
            )
        ]
      | ${SEMVER_SORT} | last // empty
    " "$EXPORT_TMP")"
  else
    SELECTED_ROW="$(jq -c --arg ch "$CHANNEL" "
      (.channels[\$ch] // []) as \$ch_members
      | [.releases[]?
          | .id as \$rid
          | select(
              (.recalled_at // null) == null
              and (.published_at // null) != null
              and ((\$rid // \"\") | test(\"^[0-9]+\\\\.[0-9]+\\\\.[0-9]+\"))
              and (
                ((\$ch_members | index(\$rid)) != null)
                or (((.channels // []) | index(\$ch)) != null)
              )
            )
        ]
      | ${SEMVER_SORT} | last // empty
    " "$EXPORT_TMP")"
  fi

  if [[ -z "$SELECTED_ROW" ]]; then
    echo "ERROR: no published, non-recalled release matched channel='${CHANNEL}' version='${TARGET_VERSION:-latest}' on ${HUB_URL}." >&2
    exit 1
  fi

  RESOLVED_VERSION="$(jq -r '.id // empty' <<<"$SELECTED_ROW")"
  MANIFEST_STR="$(jq -r '.manifest // empty' <<<"$SELECTED_ROW")"
  if [[ -z "$RESOLVED_VERSION" || -z "$MANIFEST_STR" ]]; then
    echo "ERROR: selected release row is missing id or manifest." >&2
    exit 1
  fi

  SOURCE_COMMIT="$(jq -r '.source_commit // empty' <<<"$MANIFEST_STR" 2>/dev/null || true)"
  SCHEMA_TARGET="$(jq -r '.schema_target // empty' <<<"$MANIFEST_STR" 2>/dev/null || true)"
  SOURCE_REGISTRY="$(jq -r '(.distributions.oci.registry // .distributions.oci.source_acr // empty)' <<<"$MANIFEST_STR" 2>/dev/null || true)"

  # Fallback: resolve source registry from OCI manifest ref annotation if not in manifest JSON
  if [[ -z "$SOURCE_REGISTRY" ]]; then
    oci_ref="$(curl --proto '=https' --tlsv1.2 --http1.1 -fsSL --connect-timeout 10 --max-time 20 \
      "${HUB_URL}/v2/fdai/console-v1/manifests/${RESOLVED_VERSION}" 2>/dev/null \
      | jq -r '.annotations["org.opencontainers.image.ref.name"] // empty' 2>/dev/null || true)"
    if [[ -n "$oci_ref" && "$oci_ref" == */* ]]; then
      SOURCE_REGISTRY="${oci_ref%%/*}"
    fi
  fi
  SOURCE_REGISTRY="${SOURCE_REGISTRY#https://}"
  SOURCE_REGISTRY="${SOURCE_REGISTRY#http://}"
  SOURCE_REGISTRY="${SOURCE_REGISTRY%/}"

  for comp in core-control-plane operator-service console-v1 pg-migrator isolated-executor document-ingestion-api document-processing-worker lifecycle-agent; do
    legacy=""
    [[ "$comp" == "console-v1" ]] && legacy="console-v4"
    dg="$(jq -r --arg comp "$comp" --arg legacy "$legacy" '
      (
        ((.images[]?, .optional_images[]?) | select(.component == $comp) | (.image_digest // .digest // empty))
        // (.workloads[$comp] | if type == "string" then . else (.image_digest // .digest // empty) end)
        // (.components[$comp] | if type == "string" then . else (.image_digest // .digest // empty) end)
        // (if $legacy != "" then (.images[]? | select(.component == $legacy) | (.image_digest // .digest // empty)) else empty end)
      ) // empty
    ' <<<"$MANIFEST_STR" 2>/dev/null | head -n 1 || true)"
    repo="$(jq -r --arg comp "$comp" '
      ((.images[]?, .optional_images[]?) | select(.component == $comp) | (.repository // empty)) // empty
    ' <<<"$MANIFEST_STR" 2>/dev/null | head -n 1 || true)"
    [[ -z "$repo" ]] && repo="$(repo_for_component "$comp")"
    if [[ "$dg" =~ ^sha256:[0-9a-f]{64}$ ]]; then
      TARGET_DIGESTS["$comp"]="$dg"
      TARGET_REPOS["$comp"]="$repo"
    fi
  done
fi

if [[ -z "$SOURCE_REGISTRY" || ! "$SOURCE_REGISTRY" =~ ^[a-zA-Z0-9.-]+(:[0-9]+)?$ ]]; then
  echo "ERROR: invalid or missing source OCI registry '${SOURCE_REGISTRY:-<empty>}' for release '${RESOLVED_VERSION}'." >&2
  exit 1
fi

for comp in core-control-plane operator-service console-v1 pg-migrator isolated-executor document-ingestion-api document-processing-worker lifecycle-agent; do
  if [[ -n "${TARGET_REPOS[$comp]:-}" && ! "${TARGET_REPOS[$comp]}" =~ ^[a-z0-9][a-z0-9._/-]{0,127}$ ]]; then
    echo "ERROR: invalid OCI repository name '${TARGET_REPOS[$comp]}' for component '${comp}' in release '${RESOLVED_VERSION}'." >&2
    exit 1
  fi
done

for comp in "${SELECTED_COMPONENTS[@]}"; do
  if [[ -z "${TARGET_DIGESTS[$comp]:-}" ]]; then
    echo "ERROR: release '${RESOLVED_VERSION}' manifest is missing a valid sha256 digest for '${comp}'." >&2
    exit 1
  fi
done

# The images of this update, and who signed them.
SIGNED_IMAGES=()
for comp in "${SELECTED_COMPONENTS[@]}" pg-migrator; do
  [[ "$comp" != "pg-migrator" || "$SKIP_MIGRATIONS" -eq 0 ]] || continue
  [[ -z "${TARGET_DIGESTS[$comp]:-}" ]] || SIGNED_IMAGES+=("${TARGET_REPOS[$comp]}@${TARGET_DIGESTS[$comp]}")
done
[[ "$ALLOW_UNSIGNED" != "1" ]] || export FDAI_ALLOW_UNSIGNED_IMAGES=1
fdai_check_image_signatures update-console-azure "$RESOLVED_VERSION" "$SOURCE_REGISTRY" "${SIGNED_IMAGES[@]}" || exit 1

# Determine pull mode:
# - If --direct-pull is set, OR no customer ACR exists, OR apps already pull directly from SOURCE_REGISTRY -> direct anonymous pull
USE_DIRECT_PULL=0
EFFECTIVE_REGISTRY=""
if [[ "$DIRECT_PULL" -eq 1 || -z "$TARGET_ACR_LOGIN" || "$TARGET_ACR_LOGIN" == "$SOURCE_REGISTRY" ]]; then
  USE_DIRECT_PULL=1
  EFFECTIVE_REGISTRY="$SOURCE_REGISTRY"
else
  USE_DIRECT_PULL=0
  EFFECTIVE_REGISTRY="$TARGET_ACR_LOGIN"
fi

if [[ "$RESTORE_DRILL" == run ]]; then drill_run; exit 0; fi

# ---------------------------------------------------------------------------
# Step 3: Plan display, No-op check, Downgrade guard, and version-skew guard
# ---------------------------------------------------------------------------
ALL_ALREADY_CURRENT=1
DOWNGRADE_DETECTED=0
declare -A TARGET_IMAGES=()
SKEW_ITEMS=()

for comp in "${ALL_COMPONENTS[@]}" "${EXTRA_COMPONENTS[@]}"; do
  if [[ -n "${TARGET_DIGESTS[$comp]:-}" ]]; then
    TARGET_IMAGES["$comp"]="${EFFECTIVE_REGISTRY}/${TARGET_REPOS[$comp]}@${TARGET_DIGESTS[$comp]}"
  fi
done

# Extra (non-trio) targets whose component has no pinned digest in the release cannot be updated.
_kept_idx=()
for _i in "${!T_COMP[@]}"; do
  if [[ -z "${TARGET_DIGESTS[${T_COMP[$_i]}]:-}" ]]; then
    SKEW_ITEMS+=("${T_COMP[$_i]} (${T_KIND[$_i]} ${T_NAME[$_i]}): release ${RESOLVED_VERSION} has no pinned digest; stays on ${T_CUR_IMG[$_i]}")
  else
    _kept_idx+=("$_i")
  fi
done
if [[ "${#_kept_idx[@]}" -ne "${#T_COMP[@]}" ]]; then
  _nc=(); _nk=(); _nn=(); _nco=(); _ni=(); _nr=(); _nm=()
  for _i in "${_kept_idx[@]}"; do
    _nc+=("${T_COMP[$_i]}"); _nk+=("${T_KIND[$_i]}"); _nn+=("${T_NAME[$_i]}"); _nco+=("${T_CONTAINER[$_i]}")
    _ni+=("${T_CUR_IMG[$_i]}"); _nr+=("${T_PREV_REV[$_i]}"); _nm+=("${T_MODE[$_i]}")
  done
  T_COMP=("${_nc[@]}"); T_KIND=("${_nk[@]}"); T_NAME=("${_nn[@]}"); T_CONTAINER=("${_nco[@]}")
  T_CUR_IMG=("${_ni[@]}"); T_PREV_REV=("${_nr[@]}"); T_MODE=("${_nm[@]}"); T_TGT_IMG=()
  for _i in "${!T_COMP[@]}"; do T_TGT_IMG+=(""); done
fi

for _u in "${UNSELECTED_RELEASE_WORKLOADS[@]}"; do
  IFS='|' read -r _ucomp _ukind _uname _uimg <<<"$_u"
  _udg="$(extract_image_digest "$_uimg")"
  if [[ -z "${TARGET_DIGESTS[$_ucomp]:-}" || "$_udg" != "${TARGET_DIGESTS[$_ucomp]}" ]]; then
    SKEW_ITEMS+=("${_ucomp} (${_ukind} ${_uname}): not selected; stays on ${_uimg:-<unknown>}")
  fi
done

# ---------------------------------------------------------------------------
# Step 2.5: Read-only Auth, Entra ID, Easy Auth & cross-component config preflight
# ---------------------------------------------------------------------------
aca_app_env_value() {
  local app_name="$1" env_name="$2"
  [[ -n "$app_name" && -n "${ACA_APPS_JSON:-}" ]] || return 0
  jq -r --arg n "$app_name" --arg k "$env_name" '
    .[] | select(.name == $n)
    | (.properties.template.containers[0].env // [])[]
    | select(.name == $k) | (.value // empty)
  ' <<<"$ACA_APPS_JSON" 2>/dev/null | head -n 1 || true
}

build_expected_console_redirects_json() {
  local urls=()
  if [[ -n "${CONSOLE_FQDN:-}" ]]; then
    urls+=("https://${CONSOLE_FQDN}/.auth/login/aad/callback")
  fi
  if [[ -n "${CONSOLE_CUSTOM_DOMAINS:-}" ]]; then
    local _cd
    IFS=',' read -r -a _cd_arr <<<"$CONSOLE_CUSTOM_DOMAINS"
    for _cd in "${_cd_arr[@]}"; do
      _cd="${_cd// /}"
      [[ -n "$_cd" ]] && urls+=("https://${_cd}/.auth/login/aad/callback")
    done
  fi
  if [[ "${#urls[@]}" -eq 0 ]]; then
    echo '[]'
  else
    printf '%s\n' "${urls[@]}" | jq -R . | jq -s 'unique'
  fi
}

# The sign-in settings that the Console needs in its Entra app. Existing addresses stay. The window that
# turns on logs signs in by itself, so it needs its own single-page address. The filter has no single
# quote, because the administrator command quotes it.
# shellcheck disable=SC2016
ENTRA_SIGN_IN_JQ='{
  web: {
    redirectUris: (((.web.redirectUris // []) + $add) | unique),
    implicitGrantSettings: ((.web.implicitGrantSettings // {}) + {enableIdTokenIssuance: true})
  },
  spa: {redirectUris: (((.spa.redirectUris // []) + [$add[] | split("/.auth/")[0] + "/setup/logs"]) | unique)}
}'

# One line that an Entra administrator runs in Azure Cloud Shell. It reads the app first, so it is safe to repeat.
entra_sign_in_admin_command() {
  printf "az ad app show --id %s -o json | jq -c --argjson add '%s' '%s' > fdai-sign-in.json && az rest --method PATCH --uri \"%s/v1.0/applications(appId='%s')\" --headers Content-Type=application/json --body @fdai-sign-in.json" \
    "$AUTH_APP_ID" "$(build_expected_console_redirects_json | jq -c .)" "$(tr -s '\n ' ' ' <<<"$ENTRA_SIGN_IN_JQ" | sed 's/ $//')" "$FDAI_GRAPH_ENDPOINT" "$AUTH_APP_ID"
}

# What an administrator runs to renew the client secret of the sign-in. The secret passes through a private file only.
entra_secret_admin_command() {
  local app="${APP_NAMES[console-v1]:-}" ref url identity vault store
  ref="$(az containerapp show -g "$RG" -n "$app" --query "properties.configuration.secrets[?name=='${AUTH_SECRET_NAME}'] | [0]" -o json 2>/dev/null || true)"
  url="$(jq -r '.keyVaultUrl // empty' <<<"${ref:-null}" 2>/dev/null || true)"
  identity="$(jq -r '.identity // empty' <<<"${ref:-null}" 2>/dev/null || true)"
  if [[ -n "$url" ]]; then
    vault="${url#https://}"; vault="${vault%%.*}"; url="${url%/}"
    store="az keyvault secret set --vault-name ${vault} --name ${url##*/secrets/} --file fdai-secret.txt -o none && az containerapp secret set -g ${RG} -n ${app} --secrets ${AUTH_SECRET_NAME}=keyvaultref:${url},identityref:${identity} -o none"
  else
    store="az containerapp secret set -g ${RG} -n ${app} --secrets ${AUTH_SECRET_NAME}=\"\$(cat fdai-secret.txt)\" -o none"
  fi
  echo "(umask 077; az ad app credential reset --id ${AUTH_APP_ID} --append --display-name fdai-console --years 1 --query password -o tsv | tr -d '\\r\\n' > fdai-secret.txt) && ${store} && az containerapp revision restart -g ${RG} -n ${app} --revision \"\$(az containerapp show -g ${RG} -n ${app} --query properties.latestReadyRevisionName -o tsv)\"; rm -f fdai-secret.txt"
}

# Whole days until the client secret in use expires. Entra shows its first three characters as a hint.
entra_secret_days_left() { # <app JSON> <first three characters>
  jq -r --arg hint "$2" '
    [(.passwordCredentials // [])[] | select(.endDateTime != null)] as $all
    | ([$all[] | select($hint != "" and .hint == $hint)] | if length > 0 then . else $all end)
    | map(.endDateTime | sub("\\.[0-9]+"; "") | sub("\\+00:00$"; "Z") | fromdateiso8601) | max // empty
    | (. - now) / 86400 | floor' <<<"$1" 2>/dev/null || true
}

inspect_auth_and_config_preflight() {
  echo "[update-console-azure] Running auth & configuration preflight..."
  if [[ "$RUNTIME" == "aca" ]]; then
    local con_app="${APP_NAMES[console-v1]:-}"
    local op_app="${APP_NAMES[operator-service]:-}"
    local core_app="${APP_NAMES[core-control-plane]:-}"

    # 1. Cross-component Entra tenant / API audience consistency (zero extra ARM calls)
    local t_con t_op t_core a_con a_op a_core
    t_con="$(aca_app_env_value "$con_app" "FDAI_ENTRA_TENANT_ID")"
    t_op="$(aca_app_env_value "$op_app" "FDAI_ENTRA_TENANT_ID")"
    t_core="$(aca_app_env_value "$core_app" "FDAI_ENTRA_TENANT_ID")"
    a_con="$(aca_app_env_value "$con_app" "FDAI_API_AUDIENCE")"
    a_op="$(aca_app_env_value "$op_app" "FDAI_API_AUDIENCE")"
    a_core="$(aca_app_env_value "$core_app" "FDAI_API_AUDIENCE")"
    if [[ -n "$t_con" && -n "$t_op" && "$t_con" != "$t_op" ]]; then
      AUTH_WARNINGS+=("FDAI_ENTRA_TENANT_ID mismatch between console-v1 (${t_con}) and operator-service (${t_op})")
    fi
    if [[ -n "$t_con" && -n "$t_core" && "$t_con" != "$t_core" ]]; then
      AUTH_WARNINGS+=("FDAI_ENTRA_TENANT_ID mismatch between console-v1 (${t_con}) and core-control-plane (${t_core})")
    fi
    if [[ -n "$a_con" && -n "$a_op" && "$a_con" != "$a_op" ]]; then
      AUTH_WARNINGS+=("FDAI_API_AUDIENCE mismatch between console-v1 (${a_con}) and operator-service (${a_op})")
    fi
    if [[ -n "$a_con" && -n "$a_core" && "$a_con" != "$a_core" ]]; then
      AUTH_WARNINGS+=("FDAI_API_AUDIENCE mismatch between console-v1 (${a_con}) and core-control-plane (${a_core})")
    fi

    [[ -n "$con_app" ]] || return 0

    # 2. Easy Auth config on console-v1
    local auth_json=""
    auth_json="$(az rest --method GET \
      --uri "${ARM}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${con_app}/authConfigs/current?api-version=2025-01-01" \
      -o json 2>/dev/null || true)"
    if [[ -n "$auth_json" ]] && jq -e 'type == "object" and (.properties | type == "object")' <<<"$auth_json" >/dev/null 2>&1; then
      local plat_en aad_en issuer sec_name
      plat_en="$(jq -r '.properties.platform.enabled // false' <<<"$auth_json" 2>/dev/null || echo false)"
      aad_en="$(jq -r '.properties.identityProviders.azureActiveDirectory.enabled // false' <<<"$auth_json" 2>/dev/null || echo false)"
      AUTH_APP_ID="$(jq -r '.properties.identityProviders.azureActiveDirectory.registration.clientId // empty' <<<"$auth_json" 2>/dev/null || true)"
      issuer="$(jq -r '.properties.identityProviders.azureActiveDirectory.registration.openIdIssuer // empty' <<<"$auth_json" 2>/dev/null || true)"
      sec_name="$(jq -r '.properties.identityProviders.azureActiveDirectory.registration.clientSecretSettingName // empty' <<<"$auth_json" 2>/dev/null || true)"
      [[ -n "$sec_name" ]] && AUTH_SECRET_NAME="$sec_name"
      if [[ "$issuer" =~ ([0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}) ]]; then
        AUTH_TENANT_ID="${BASH_REMATCH[1]}"
      fi
      [[ -z "$AUTH_TENANT_ID" ]] && AUTH_TENANT_ID="$t_con"
      if [[ "$AUTH_APP_ID" == "00000000-0000-0000-0000-000000000000" ]]; then
        # Installed without the right to register an Entra app. There is no secret to renew and nobody can sign in yet.
        AUTH_APP_ID=""
        AUTH_WARNINGS+=("the Console sign-in is not set up yet, so nobody can sign in. The update does not change that. Finish it with the command on the last page of the setup, or run the installer again with --entra-app-id <application ID>")
      elif [[ "$plat_en" == "true" && "$aad_en" == "true" && -n "$AUTH_APP_ID" ]]; then
        CONSOLE_AUTH_ENABLED=1
        AUTH_CONFIG_JSON="$auth_json"
      elif [[ -n "$t_con" || -n "$a_con" ]]; then
        AUTH_CONFIG_NEEDS_REPAIR=1
        AUTH_DRIFT_REASONS+=("Easy Auth on '${con_app}' is disabled or missing Entra clientId (platform.enabled=${plat_en}, aad.enabled=${aad_en})")
      fi
    elif [[ -n "$t_con" || -n "$a_con" ]]; then
      AUTH_CONFIG_NEEDS_REPAIR=1
      AUTH_DRIFT_REASONS+=("Easy Auth authConfigs/current is missing on '${con_app}' despite FDAI Entra env vars")
    fi

    # 3. Cross-component easy-auth-assertion-key / operator-control-token hash consistency (zero secret logging)
    if [[ "$CONSOLE_AUTH_ENABLED" -eq 1 || -n "$t_con" ]]; then
      if [[ -n "$op_app" ]]; then
        local k_con k_op h_con h_op
        k_con="$(az containerapp secret show -g "$RG" -n "$con_app" --secret-name easy-auth-assertion-key --query value -o tsv 2>/dev/null || true)"
        k_op="$(az containerapp secret show -g "$RG" -n "$op_app" --secret-name easy-auth-assertion-key --query value -o tsv 2>/dev/null || true)"
        if [[ -n "$k_con" && -n "$k_op" ]]; then
          h_con="$(printf '%s' "$k_con" | fdai_sha256)"
          h_op="$(printf '%s' "$k_op" | fdai_sha256)"
          if [[ "$h_con" != "$h_op" ]]; then
            AUTH_WARNINGS+=("easy-auth-assertion-key mismatch between '${con_app}' and '${op_app}' (console -> operator requests will fail with 401)")
          fi
        fi
        unset k_con k_op h_con h_op
      fi
      if [[ -n "$op_app" && -n "$core_app" ]]; then
        local c_op c_core hc_op hc_core
        c_op="$(az containerapp secret show -g "$RG" -n "$op_app" --secret-name operator-control-token --query value -o tsv 2>/dev/null || true)"
        c_core="$(az containerapp secret show -g "$RG" -n "$core_app" --secret-name operator-control-token --query value -o tsv 2>/dev/null || true)"
        if [[ -n "$c_op" && -n "$c_core" ]]; then
          hc_op="$(printf '%s' "$c_op" | fdai_sha256)"
          hc_core="$(printf '%s' "$c_core" | fdai_sha256)"
          if [[ "$hc_op" != "$hc_core" ]]; then
            AUTH_WARNINGS+=("operator-control-token mismatch between '${op_app}' and '${core_app}' (operator -> core control calls will fail)")
          fi
        fi
        unset c_op c_core hc_op hc_core
      fi
    fi

    # 4. Easy Auth client secret OAuth2 validation + Entra app registration check
    if [[ "$CONSOLE_AUTH_ENABLED" -eq 1 && -n "$AUTH_APP_ID" ]]; then
      local cur_entra_secret="" _sec_rc=0
      cur_entra_secret="$(az containerapp secret show -g "$RG" -n "$con_app" --secret-name "$AUTH_SECRET_NAME" --query value -o tsv 2>/dev/null || true)"
      if [[ -z "$cur_entra_secret" ]]; then
        AUTH_SECRET_NEEDS_REPAIR=1
        AUTH_DRIFT_REASONS+=("Easy Auth secret '${AUTH_SECRET_NAME}' is missing/empty on '${con_app}'; will rotate and restart console")
      elif [[ -n "$AUTH_TENANT_ID" ]]; then
        fdai_validate_entra_client_secret "$AUTH_APP_ID" "$AUTH_TENANT_ID" "$cur_entra_secret" || _sec_rc=$?
        if [[ "$_sec_rc" -eq 1 ]]; then
          AUTH_SECRET_NEEDS_REPAIR=1
          AUTH_DRIFT_REASONS+=("Easy Auth secret '${AUTH_SECRET_NAME}' on '${con_app}' is corrupted or rejected by Entra (AADSTS7000215/7000222); will rotate and restart console")
        elif [[ "$_sec_rc" -eq 2 ]]; then
          AUTH_WARNINGS+=("Could not reach Entra token endpoint to validate '${AUTH_SECRET_NAME}' (network unavailable)")
        fi
      fi
      local secret_hint="${cur_entra_secret:0:3}" secret_days
      unset cur_entra_secret

      local app_json=""
      app_json="$(az ad app show --id "$AUTH_APP_ID" -o json 2>/dev/null || true)"
      if [[ -n "$app_json" ]] && jq -e 'type == "object" and ((.id // "") != "")' <<<"$app_json" >/dev/null 2>&1; then
        AUTH_OBJ_ID="$(jq -r '.id // empty' <<<"$app_json")"
        secret_days="$(entra_secret_days_left "$app_json" "$secret_hint")"
        if [[ "$AUTH_SECRET_NEEDS_REPAIR" -eq 0 && -n "$secret_days" && "$secret_days" -le 30 ]]; then
          AUTH_SECRET_WARNING="the client secret of the Console sign-in expires in ${secret_days} day(s). After that nobody can sign in. An Entra administrator or the owner of the app can renew it now: $(entra_secret_admin_command)"
        fi
        local id_tok_en exp_redirects missing_redirects owner_role_id
        id_tok_en="$(jq -r '.web.implicitGrantSettings.enableIdTokenIssuance // false' <<<"$app_json" 2>/dev/null || echo false)"
        if [[ "$id_tok_en" != "true" ]]; then
          AUTH_APP_NEEDS_PATCH=1
          AUTH_DRIFT_REASONS+=("Entra app ${AUTH_APP_ID} has enableIdTokenIssuance=${id_tok_en}; will enable for Easy Auth hybrid login")
        fi
        exp_redirects="$(build_expected_console_redirects_json)"
        missing_redirects="$(jq -r --argjson exp "$exp_redirects" '
          ($exp - (.web.redirectUris // []))
          + ([$exp[] | split("/.auth/")[0] + "/setup/logs"] - (.spa.redirectUris // [])) | join(", ")
        ' <<<"$app_json" 2>/dev/null || true)"
        if [[ -n "$missing_redirects" ]]; then
          AUTH_APP_NEEDS_PATCH=1
          AUTH_DRIFT_REASONS+=("Entra app ${AUTH_APP_ID} is missing redirect URI(s): ${missing_redirects}")
        fi
        owner_role_id="$(jq -r '(.appRoles // [])[] | select(.value == "Owner" and (.isEnabled // true)) | .id' <<<"$app_json" 2>/dev/null | head -n 1 || true)"
        if [[ -z "$owner_role_id" ]]; then
          AUTH_WARNINGS+=("Entra app ${AUTH_APP_ID} has no enabled 'Owner' appRole; signed-in operators may see 'RBAC: access denied'")
        else
          local sp_id="" assigned_cnt=""
          sp_id="$(az ad sp show --id "$AUTH_APP_ID" --query id -o tsv 2>/dev/null || true)"
          if [[ -n "$sp_id" ]]; then
            assigned_cnt="$(az rest --method GET \
              --uri "${FDAI_GRAPH_ENDPOINT}/v1.0/servicePrincipals/${sp_id}/appRoleAssignedTo" \
              --query "length(value[?appRoleId=='${owner_role_id}'])" -o tsv 2>/dev/null || true)"
            if [[ "$assigned_cnt" == "0" ]]; then
              AUTH_WARNINGS+=("Entra app ${AUTH_APP_ID} has 0 users assigned to the 'Owner' appRole (browsers will see 'RBAC: access denied' until an Owner is assigned)")
              AUTH_OWNER_HANDOFF_CLI="USER_OID=\$(az ad signed-in-user show --query id -o tsv) && az rest --method POST --uri \"${FDAI_GRAPH_ENDPOINT}/v1.0/servicePrincipals/${sp_id}/appRoleAssignedTo\" --headers \"Content-Type=application/json\" --body '{\"principalId\":\"'\"\${USER_OID}\"'\",\"resourceId\":\"${sp_id}\",\"appRoleId\":\"${owner_role_id}\"}'"
            fi
          fi
        fi
      elif [[ "$SKIP_AUTH_REPAIR" -eq 0 ]]; then
        AUTH_APP_WARNING="the sign-in app could not be read, so its sign-in addresses were not checked. If turning on logs in the Console fails at the sign-in, an Entra administrator can run: $(entra_sign_in_admin_command)"
      fi
    fi
  elif [[ "$RUNTIME" == "aks" ]]; then
    if ! kubectl -n "$K8S_NAMESPACE" get secret fdai-kv-operator >/dev/null 2>&1 \
      && ! kubectl -n "$K8S_NAMESPACE" get secret fdai-easy-auth-secret >/dev/null 2>&1; then
      AUTH_WARNINGS+=("AKS secret 'fdai-kv-operator' (or 'fdai-easy-auth-secret' of an older installation) not found in namespace '${K8S_NAMESPACE}'")
    fi
    if ! kubectl -n "$K8S_NAMESPACE" get secret fdai-kv-core >/dev/null 2>&1 \
      && ! kubectl -n "$K8S_NAMESPACE" get secret fdai-control-token-secret >/dev/null 2>&1; then
      AUTH_WARNINGS+=("AKS secret 'fdai-kv-core' (or 'fdai-control-token-secret' of an older installation) not found in namespace '${K8S_NAMESPACE}'")
    fi
  fi
}

update_stage plan
inspect_auth_and_config_preflight

# ---------------------------------------------------------------------------
# Step 2.6: Read-only preflight of Core's observation access (subscriptions, reader identities)
# ---------------------------------------------------------------------------
OBSERVER_ACCESS_PENDING=0
OBSERVER_ACCESS_STATUS="skipped"
OBSERVER_CORE_ENV_JSON='{}'
OBSERVER_CORE_ATTACHED_JSON='[]'

observer_core_env() { jq -r --arg k "$1" '.[$k] // empty' <<<"$OBSERVER_CORE_ENV_JSON"; }

# Env values and identities that Core still lacks (one line each).
observer_core_missing() {
  local kv id
  for kv in "${OA_CORE_ENV[@]}"; do
    [[ "$(observer_core_env "${kv%%=*}")" == "${kv#*=}" ]] || echo "env ${kv%%=*}"
  done
  [[ "$RUNTIME" == "aca" ]] || return 0
  for id in "${OA_POOL_IDS[@]}"; do
    jq -e --arg i "${id,,}" 'index($i)' <<<"$OBSERVER_CORE_ATTACHED_JSON" >/dev/null || echo "identity ${id##*/}"
  done
}

inspect_observer_access() {
  local core="${APP_NAMES[core-control-plane]:-}" client principal="" obj
  if [[ "$SKIP_OBSERVER_ACCESS" != "0" ]]; then OBSERVER_ACCESS_STATUS="skipped (--skip-observer-access)"; return 0; fi
  if [[ -z "$core" || "${COMP_SELECTED[core-control-plane]:-0}" != "1" ]]; then
    OBSERVER_ACCESS_STATUS="skipped (Core is not part of this update)"; return 0
  fi
  if [[ "$RUNTIME" == "aca" ]]; then
    obj="$(jq -c --arg n "$core" '.[] | select(.name == $n)' <<<"$ACA_APPS_JSON")"
    OBSERVER_CORE_ENV_JSON="$(jq -c '[(.properties.template.containers[0].env // [])[] | select(.value != null) | {(.name): .value}] | add // {}' <<<"$obj")"
    OBSERVER_CORE_ATTACHED_JSON="$(jq -c '[(.identity.userAssignedIdentities // {}) | keys[] | ascii_downcase]' <<<"$obj")"
  else
    obj="$(kubectl -n "$K8S_NAMESPACE" get "deployment/${core}" -o json 2>/dev/null || echo '{}')"
    OBSERVER_CORE_ENV_JSON="$(jq -c '[(.spec.template.spec.containers[0].env // [])[]? | select(.value != null) | {(.name): .value}] | add // {}' <<<"$obj" 2>/dev/null || echo '{}')"
  fi
  case "$(observer_core_env FDAI_OBSERVE_SCOPE):$(observer_core_env FDAI_OBSERVE_SCOPE_PINNED)" in
    rg:*|subscription:1)
      OBSERVER_ACCESS_STATUS="unchanged (this installation is limited to $(observer_core_env FDAI_OBSERVE_SCOPE) scope)"
      return 0 ;;
  esac
  client="$(observer_core_env FDAI_AZURE_CLIENT_ID)"
  client="${client:-$(observer_core_env AZURE_CLIENT_ID)}"
  if [[ -n "$client" ]]; then
    principal="$(az_retry identity list -g "$RG" -o json 2>/dev/null \
      | jq -r --arg c "${client,,}" '[.[] | select((.clientId // "" | ascii_downcase) == $c) | .principalId][0] // empty' 2>/dev/null || true)"
  fi
  if [[ -z "$principal" ]]; then
    OBSERVER_ACCESS_STATUS="not checked (Core's managed identity was not found in '${RG}')"; return 0
  fi
  OA_RG="$RG"; OA_SUB_ID="$SUB_ID"; OA_REGION="$RG_LOCATION"; OA_LOG="update-console-azure"
  OA_CORE_PRINCIPAL="$principal"
  OA_MANAGEMENT_GROUP="$(observer_core_env FDAI_OBSERVE_MANAGEMENT_GROUP)"
  OA_TENANT_ID="$(command az account show --subscription "$SUB_ID" --query tenantId -o tsv 2>/dev/null || true)"
  if ! fdai_is_guid "$OA_TENANT_ID" || ! fdai_oa_inspect; then
    OBSERVER_ACCESS_STATUS="not checked (could not read the subscriptions of this tenant)"; return 0
  fi
  if [[ "$OA_STATE" == "ready" && -z "$(observer_core_missing)" ]]; then
    OBSERVER_ACCESS_STATUS="up to date (${OA_SUBS_TOTAL} subscription(s), ${#OA_POOL_NAMES[@]} reader identity(ies))"
    return 0
  fi
  OBSERVER_ACCESS_PENDING=1
  OBSERVER_ACCESS_STATUS="UPDATE REQUIRED (${OA_SUBS_TOTAL} subscription(s) in this tenant)"
  [[ -z "$(observer_core_missing)" ]] || OA_PLAN+=("connect the reader identities and subscription list to Core (${core})")
}

inspect_observer_access

# ---------------------------------------------------------------------------
# Step 2.65: Read-only check of mandatory monitoring in Core
# ---------------------------------------------------------------------------
MONITORING_PENDING=0
MONITORING_STATUS="not checked"
MONITORING_WARNING=""
MONITORING_CORE_ENV_JSON='[]'

# Prints unset, ref, on or off, reading a literal the way Core does (an empty value means off).
monitoring_env_state() {
  jq -r --arg k "$1" '[.[] | select(.name == $k)] | last
    | if . == null then "unset"
      elif (.secretRef // .valueFrom) != null then "ref"
      elif ((.value // "") | gsub("^\\s+|\\s+$"; "") | ascii_downcase | IN("1", "true", "yes", "on", "enabled")) then "on"
      else "off" end' <<<"$MONITORING_CORE_ENV_JSON"
}

inspect_mandatory_monitoring() {
  local core="${APP_NAMES[core-control-plane]:-}" env_json="" enabled scheduler reason=""
  if [[ -z "$core" ]]; then
    reason="Core was not found"
  elif [[ "$RUNTIME" == "aca" ]]; then
    env_json="$(jq -c --arg n "$core" '[.[] | select(.name == $n)][0].properties.template.containers[0].env // []' <<<"$ACA_APPS_JSON" 2>/dev/null || true)"
  else
    env_json="$(kubectl -n "$K8S_NAMESPACE" get "deployment/${core}" -o json 2>/dev/null \
      | jq -c '.spec.template.spec.containers[0].env // []' 2>/dev/null || true)"
  fi
  if [[ -z "$reason" && -z "$env_json" ]]; then reason="Core's settings could not be read"; fi
  if [[ -z "$reason" ]]; then
    MONITORING_CORE_ENV_JSON="$env_json"
    enabled="$(monitoring_env_state FDAI_MANDATORY_MONITORING_ENABLED)"
    scheduler="$(monitoring_env_state FDAI_MANDATORY_SCHEDULER_ENABLED)"
    [[ "$enabled" != "ref" && "$scheduler" != "ref" ]] || reason="Core reads the setting from a secret or ConfigMap"
  fi
  if [[ -n "$reason" ]]; then
    MONITORING_STATUS="not checked (${reason})"
    if [[ "$ENABLE_MANDATORY_MONITORING" -eq 1 ]]; then
      echo "ERROR: --enable-mandatory-monitoring cannot be applied: ${reason}." >&2
      exit 2
    fi
    return 0
  fi
  if [[ "$enabled" != "off" && "$scheduler" == "on" ]]; then
    MONITORING_STATUS="on"
  elif [[ "$ENABLE_MANDATORY_MONITORING" -eq 1 ]]; then
    MONITORING_PENDING=1
    MONITORING_STATUS="WILL BE TURNED ON (--enable-mandatory-monitoring)"
    [[ "$enabled" != "off" ]] || MONITORING_STATUS+="; it was turned off with FDAI_MANDATORY_MONITORING_ENABLED"
  elif [[ "$enabled" == "off" ]]; then
    MONITORING_STATUS="off by choice (FDAI_MANDATORY_MONITORING_ENABLED); this update keeps it off"
  else
    MONITORING_STATUS="NOT RUNNING (scheduled collection is not configured on Core)"
    MONITORING_WARNING="mandatory monitoring does not run on this installation, and this update does not change that. To turn it on, run the update again with --enable-mandatory-monitoring."
  fi
}

print_monitoring_warning() {
  [[ -n "$MONITORING_WARNING" ]] || return 0
  echo "[update-console-azure] WARNING: ${MONITORING_WARNING}" >&2
}

inspect_mandatory_monitoring

# ---------------------------------------------------------------------------
# Step 2.66: Read-only check of the optional account menu photo permission
# ---------------------------------------------------------------------------
# An update does not change the account menu settings of the Console. The updater reports a
# missing Microsoft Graph permission and never grants it.
ACCOUNT_PHOTO_STATUS=""
ACCOUNT_PHOTO_PRINCIPAL=""
inspect_account_photo_access() {
  local console="${APP_NAMES[console-v1]:-}" env_json client
  [[ -n "$console" ]] || return 0
  if [[ "$RUNTIME" == "aca" ]]; then
    env_json="$(jq -c --arg n "$console" '[.[] | select(.name == $n) | .properties.template.containers[0].env // [] | .[]]' <<<"$ACA_APPS_JSON" 2>/dev/null)" || return 0
  else
    env_json="$(kubectl -n "$K8S_NAMESPACE" get "deployment/${console}" -o json 2>/dev/null | jq -c '.spec.template.spec.containers[0].env // []' 2>/dev/null)" || return 0
  fi
  jq -e 'any(.[]; .name == "FDAI_CONSOLE_ACCOUNT_PHOTO" and .value == "graph")' <<<"${env_json:-[]}" >/dev/null 2>&1 || return 0
  client="$(jq -r '[.[] | select(.name == "AZURE_CLIENT_ID") | .value][0] // empty' <<<"$env_json")"
  if [[ -n "$client" ]]; then
    ACCOUNT_PHOTO_PRINCIPAL="$(az_retry identity list -g "$RG" -o json 2>/dev/null \
      | jq -r --arg c "${client,,}" '[.[] | select((.clientId // "" | ascii_downcase) == $c) | .principalId][0] // empty' 2>/dev/null || true)"
  fi
  if [[ -z "$ACCOUNT_PHOTO_PRINCIPAL" ]]; then
    ACCOUNT_PHOTO_STATUS="not checked (the Console managed identity was not found in '${RG}')"
    return 0
  fi
  case "$(fdai_photo_access_state "$ACCOUNT_PHOTO_PRINCIPAL")" in
    present) ACCOUNT_PHOTO_STATUS="up to date" ;;
    missing) ACCOUNT_PHOTO_STATUS="PERMISSION MISSING (${FDAI_PHOTO_PERMISSION}); the menu shows initials" ;;
    *) ACCOUNT_PHOTO_STATUS="not checked (Microsoft Graph permissions could not be read)" ;;
  esac
}

inspect_account_photo_access

# ---------------------------------------------------------------------------
# Step 2.67: Read-only check of the Microsoft 365 mail app registration
# ---------------------------------------------------------------------------
MAIL_APP_STATUS=""
MAIL_APP_PENDING=0
MAIL_APP_RECORDED=""
MAIL_APP_OPEN_RETURN=0
# app_env_json <component> - prints the settings of the app as [{name, value}].
app_env_json() {
  local app="${APP_NAMES[$1]:-}"
  if [[ "$RUNTIME" == "aca" ]]; then
    jq -c --arg n "$app" '[.[] | select(.name == $n) | .properties.template.containers[0].env // [] | .[]]' <<<"$ACA_APPS_JSON" 2>/dev/null
  else
    kubectl -n "$K8S_NAMESPACE" get "deployment/${app}" -o json 2>/dev/null | jq -c '.spec.template.spec.containers[0].env // []' 2>/dev/null
  fi
}
# app_identity_principal <component> - prints the principal ID of the managed identity the app selects.
app_identity_principal() {
  local app="${APP_NAMES[$1]:-}" env_json client
  [[ -n "$app" ]] || return 0
  env_json="$(app_env_json "$1")" || return 0
  [[ "$1" != "console-v1" ]] || echo "recorded=$(jq -r '[.[] | select(.name == "FDAI_GRAPH_MAIL_APP_ID") | .value][0] // empty' <<<"${env_json:-[]}")"
  client="$(jq -r '[("AZURE_CLIENT_ID", "FDAI_AZURE_CLIENT_ID") as $k | .[] | select(.name == $k) | .value // "" | select(. != "")][0] // empty' <<<"${env_json:-[]}")"
  [[ -n "$client" ]] || return 0
  az_retry identity list -g "$RG" -o json 2>/dev/null \
    | jq -r --arg c "${client,,}" '[.[] | select((.clientId // "" | ascii_downcase) == $c) | .principalId][0] // empty | "principal=\(.)"' 2>/dev/null || true
}
inspect_edition

inspect_mail_app() {
  local console core tenant domain origins=() domains=()
  if [[ "$SKIP_M365_MAIL_APP" != "0" ]]; then MAIL_APP_STATUS="skipped (--skip-m365-mail-app)"; return 0; fi
  if [[ -z "${APP_NAMES[console-v1]:-}" || "${COMP_SELECTED[console-v1]:-0}" != "1" ]]; then
    MAIL_APP_STATUS="skipped (the Console is not part of this update)"; return 0
  fi
  console="$(app_identity_principal console-v1)"
  core="$(app_identity_principal core-control-plane | sed -n 's/^principal=//p')"
  MAIL_APP_RECORDED="$(sed -n 's/^recorded=//p' <<<"$console")"
  console="$(sed -n 's/^principal=//p' <<<"$console")"
  if [[ -z "$console" ]]; then MAIL_APP_STATUS="not checked (the Console managed identity was not found in '${RG}')"; return 0; fi
  tenant="$(command az account show --subscription "$SUB_ID" --query tenantId -o tsv 2>/dev/null || true)"
  [[ -z "${CONSOLE_FQDN:-}" ]] || origins+=("https://${CONSOLE_FQDN}")
  IFS=',' read -r -a domains <<<"$CONSOLE_CUSTOM_DOMAINS"
  for domain in "${domains[@]}"; do [[ -z "$domain" ]] || origins+=("https://${domain}"); done
  if ! fdai_is_guid "$tenant" \
    || ! fdai_mail_app_inspect "$MAIL_APP_RECORDED" "fdai-mail-${RG}" "$tenant" "$console" "$core" "${origins[@]}"; then
    MAIL_APP_STATUS="not checked (app registrations could not be read; the Console mail card shows the commands)"; return 0
  fi
  if [[ -n "$AUTH_CONFIG_JSON" && "$SKIP_AUTH_REPAIR" -eq 0 ]] && ! fdai_easy_auth_allows_path "$FDAI_MAIL_APPROVAL_PATH" <<<"$AUTH_CONFIG_JSON"; then
    MAIL_APP_OPEN_RETURN=1
    MAIL_APP_PLAN+=("let ${FDAI_MAIL_APPROVAL_PATH}, where the approval returns, open without a Console sign-in")
  fi
  if [[ "$MAIL_APP_STATE" == "ready" && "${MAIL_APP_RECORDED,,}" == "${MAIL_APP_ID,,}" && "$MAIL_APP_OPEN_RETURN" -eq 0 ]]; then
    MAIL_APP_STATUS="ready (app ${MAIL_APP_ID})"; return 0
  fi
  [[ "${MAIL_APP_RECORDED,,}" == "${MAIL_APP_ID,,}" && -n "$MAIL_APP_ID" ]] || MAIL_APP_PLAN+=("tell the Console the application ID")
  [[ -n "$core" || -z "${APP_NAMES[core-control-plane]:-}" ]] || MAIL_APP_PLAN+=("NOT included: Core's managed identity was not found in '${RG}', so alert mail needs the command on the mail card")
  MAIL_APP_PENDING=1
  MAIL_APP_STATUS="WILL BE PREPARED (disable with --skip-m365-mail-app)"
}

inspect_mail_app

# The FDAI icons and the Teams start page must open without a sign-in. This goes with an update and never causes one.
ICON_PATHS_PENDING=0
if [[ -n "$AUTH_CONFIG_JSON" && "$SKIP_AUTH_REPAIR" -eq 0 && "${COMP_SELECTED[console-v1]:-0}" == "1" ]] \
  && ! fdai_easy_auth_allows_path "${FDAI_CONSOLE_OPEN_PATHS[@]}" <<<"$AUTH_CONFIG_JSON"; then
  ICON_PATHS_PENDING=1
fi

# Read-only check of the mail Logic App.
MAIL_LOGIC_STATUS=""
MAIL_LOGIC_PENDING=0
declare -A MAIL_LOGIC_RECORDED=() # what the apps have now, as "<component> <setting>"
mail_logic_matches() {
  [[ "${MAIL_LOGIC_RECORDED[console-v1 FDAI_MAIL_LOGIC_APP_URL]:-}" == "$MAIL_LOGIC_URL" \
    && "${MAIL_LOGIC_RECORDED[console-v1 FDAI_MAIL_CONNECTION_ID]:-}" == "$MAIL_LOGIC_CONNECTION_ID" ]] || return 1
  ! mail_logic_core_selected || [[ "${MAIL_LOGIC_RECORDED[core-control-plane FDAI_MAIL_LOGIC_APP_URL]:-}" == "$MAIL_LOGIC_URL" ]]
}
mail_logic_core_selected() { [[ -n "${APP_NAMES[core-control-plane]:-}" && "${COMP_SELECTED[core-control-plane]:-0}" == "1" ]]; }
inspect_mail_logic_app() {
  local console core tenant err comp key
  if [[ "$SKIP_MAIL_LOGIC_APP" != "0" ]]; then MAIL_LOGIC_STATUS="skipped (--skip-mail-logic-app)"; return 0; fi
  if [[ -z "${APP_NAMES[console-v1]:-}" || "${COMP_SELECTED[console-v1]:-0}" != "1" ]]; then
    MAIL_LOGIC_STATUS="skipped (the Console is not part of this update)"; return 0
  fi
  console="$(app_identity_principal console-v1 | sed -n 's/^principal=//p')"
  core="$(app_identity_principal core-control-plane | sed -n 's/^principal=//p')"
  if [[ -z "$console" ]]; then MAIL_LOGIC_STATUS="not checked (the Console managed identity was not found in '${RG}')"; return 0; fi
  tenant="$(command az account show --subscription "$SUB_ID" --query tenantId -o tsv 2>/dev/null || true)"
  err="$(mktemp)"
  TEMP_FILES+=("$err")
  if ! fdai_is_guid "$tenant" || ! fdai_mail_logic_inspect "$SUB_ID" "$RG" "${ACA_REGION:-$RG_LOCATION}" "$tenant" "$console" "$core" 2>"$err"; then
    MAIL_LOGIC_STATUS="not checked ($(head -n 1 "$err" | grep . || echo "the tenant could not be read"))"; return 0
  fi
  if [[ "$MAIL_LOGIC_STATE" == "unsupported" ]]; then MAIL_LOGIC_STATUS="not available in this Azure cloud"; return 0; fi
  for comp in console-v1 core-control-plane; do
    for key in FDAI_MAIL_LOGIC_APP_URL FDAI_MAIL_CONNECTION_ID; do
      MAIL_LOGIC_RECORDED["$comp $key"]="$(app_env_json "$comp" | jq -r --arg k "$key" '[.[] | select(.name == $k) | .value][0] // empty' 2>/dev/null || true)"
    done
  done
  if [[ "$MAIL_LOGIC_STATE" == "ready" ]] && mail_logic_matches; then MAIL_LOGIC_STATUS="ready (${FDAI_MAIL_LOGIC_NAME})"; return 0; fi
  mail_logic_matches && [[ -n "$MAIL_LOGIC_URL" ]] || MAIL_LOGIC_PLAN+=("tell the Console$(! mail_logic_core_selected || echo " and Core") its address")
  [[ -n "$core" || -z "${APP_NAMES[core-control-plane]:-}" ]] || MAIL_LOGIC_PLAN+=("NOT included: Core's managed identity was not found in '${RG}', so Core cannot send alert mail this way")
  MAIL_LOGIC_PENDING=1
  MAIL_LOGIC_STATUS="WILL BE PREPARED (disable with --skip-mail-logic-app)"
}

inspect_mail_logic_app

# ---------------------------------------------------------------------------
# Step 2.7: Read-only Azure OpenAI access preflight
# ---------------------------------------------------------------------------
# Prints {endpoint, deployment, client_id, principal_id} for one installed app.
app_openai_settings() {
  local app="$1" doc
  if [[ "$RUNTIME" == "aca" ]]; then
    doc="$(jq -c --arg n "$app" '.[] | select(.name == $n)
      | {env: (.properties.template.containers[0].env // []), identity: (.identity // {})}' <<<"$ACA_APPS_JSON")" || return 1
  else
    doc="$(kubectl -n "$K8S_NAMESPACE" get deployment "$app" -o json 2>/dev/null \
      | jq -c --argjson ids "$AKS_IDENTITIES_JSON" '{env: (.spec.template.spec.containers[0].env // []), identity: {userAssignedIdentities: $ids}}')" || return 1
  fi
  jq -c '
    (.env | map({key: .name, value: (.value // "")}) | from_entries) as $env
    | (($env.AZURE_CLIENT_ID // $env.FDAI_AZURE_CLIENT_ID // "") | ascii_downcase) as $cid
    | [.identity.userAssignedIdentities // {} | .[]] as $uami
    | { endpoint: ($env.AZURE_OPENAI_ENDPOINT // ""), deployment: ($env.AZURE_OPENAI_DEPLOYMENT_NAME // ""), api_version: ($env.AZURE_OPENAI_API_VERSION // ""),
        network_mode: ($env.FDAI_NETWORK_MODE // ""), client_id: $cid,
        principal_id: (
          if $cid != "" then ([$uami[] | select(((.clientId // "") | ascii_downcase) == $cid) | .principalId][0] // "")
          else (.identity.principalId // "") end) }' <<<"$doc"
}

declare -A AI_APPS=()     # the AI settings that each app has now
declare -A AI_ACCOUNTS=() # the account behind them, empty when it is not visible
AI_UNBOUND=()
AI_UNREADABLE=0
AI_NETWORK_MODE=""
inspect_openai_access() {
  [[ "$SKIP_OPENAI_ACCESS" -eq 0 ]] || return 0
  local comp app cfg endpoint principal account
  local -A accounts=()
  local FDAI_AZ_DEADLINE=$((SECONDS + FDAI_AI_MODEL_READ_SECS))
  AKS_IDENTITIES_JSON='{}'
  if [[ "$RUNTIME" == "aks" ]]; then
    AKS_IDENTITIES_JSON="$(az identity list -g "$RG" -o json 2>/dev/null | jq -c 'map({key: .id, value: {clientId, principalId}}) | from_entries' 2>/dev/null || true)"
    [[ -n "$AKS_IDENTITIES_JSON" ]] || AKS_IDENTITIES_JSON='{}'
  fi
  for comp in "${ALL_COMPONENTS[@]}"; do
    app="${APP_NAMES[$comp]:-}"
    [[ -n "$app" ]] || continue
    if ! cfg="$(app_openai_settings "$app")" || [[ -z "$cfg" ]]; then
      OPENAI_WARNINGS+=("${comp}: could not read its Azure OpenAI settings, so access was not checked.")
      AI_UNREADABLE=1
      continue
    fi
    endpoint="$(jq -r '.endpoint' <<<"$cfg")"
    AI_APPS["$comp"]="$cfg"
    [[ "$comp" != "core-control-plane" ]] || AI_NETWORK_MODE="$(jq -r '.network_mode' <<<"$cfg")"
    if [[ -z "$endpoint" || -z "$(jq -r '.deployment' <<<"$cfg")" ]]; then
      AI_UNBOUND+=("$comp")
      continue
    fi
    principal="$(jq -r '.principal_id' <<<"$cfg")"
    if [[ -z "$principal" ]]; then
      OPENAI_WARNINGS+=("${comp}: could not determine which managed identity it uses, so access to ${endpoint} was not checked.")
      continue
    fi
    if [[ -z "${accounts[$endpoint]+set}" ]]; then
      account="$(fdai_openai_account_for_endpoint "$endpoint" "$SUB_ID")" || true
      accounts["$endpoint"]="$(jq -r '.id // empty' <<<"${account:-null}")"
    fi
    account="${accounts[$endpoint]}"
    AI_ACCOUNTS["$comp"]="$account"
    if [[ -z "$account" ]]; then
      OPENAI_WARNINGS+=("${comp}: could not find the account behind ${endpoint} in the subscriptions you can read, so access was not checked. AI features fail unless identity ${principal} holds '${FDAI_OPENAI_ROLE}' on it.")
      continue
    fi
    case "$(fdai_openai_role_state "$principal" "$account")" in
      present) OPENAI_VERIFIED=$((OPENAI_VERIFIED + 1)) ;;
      missing) OPENAI_GRANTS+=("${comp}|${principal}|${account}") ;;
      *) OPENAI_WARNINGS+=("${comp}: role assignments on ${account##*/} could not be read. If AI features fail, an Azure RBAC admin can run: $(fdai_openai_grant_command "$principal" "$account")") ;;
    esac
  done
}

# Never fails the update: a missing AI role does not make the new release unhealthy.
grant_openai_access() {
  local item comp principal account err FDAI_AZ_DEADLINE=$((SECONDS + FDAI_AI_MODEL_READ_SECS))
  for item in "${OPENAI_GRANTS[@]}"; do
    IFS='|' read -r comp principal account <<<"$item"
    if err="$(fdai_ensure_openai_role "$principal" "$account" 2>&1)"; then
      echo "[update-console-azure] Granted '${FDAI_OPENAI_ROLE}' on ${account##*/} to ${comp} (identity ${principal}); it can take a few minutes to apply."
    else
      OPENAI_WARNINGS+=("${comp}: could not grant '${FDAI_OPENAI_ROLE}' on ${account##*/} (${err#ERROR: }). AI features fail until an Azure RBAC admin runs: $(fdai_openai_grant_command "$principal" "$account")")
      echo "[update-console-azure] WARNING: Azure OpenAI: ${OPENAI_WARNINGS[-1]}" >&2
    fi
  done
}

print_access_warnings() {
  local msg
  [[ -z "$AUTH_APP_WARNING" ]] || echo "[update-console-azure] WARNING: ${AUTH_APP_WARNING}" >&2
  [[ -z "$AUTH_SECRET_WARNING" ]] || echo "[update-console-azure] WARNING: ${AUTH_SECRET_WARNING}" >&2
  [[ -z "$AI_MODEL_WARNING" ]] || echo "[update-console-azure] WARNING: ${AI_MODEL_WARNING}" >&2
  [[ "${#OPENAI_WARNINGS[@]}" -gt 0 ]] || return 0
  for msg in "${OPENAI_WARNINGS[@]}"; do
    echo "[update-console-azure] WARNING: Azure OpenAI: ${msg}" >&2
  done
}

inspect_openai_access

# Read-only check of the AI model. AI_MODEL_PLAN is what this update does after approval:
#   share   - some apps have a model, the others get the same one
#   connect - no app has a model, but a usable one exists
#   create  - nothing usable exists, or the model in the account of this installation is gone
AI_MODEL_PENDING=0
AI_MODEL_PLAN=""
AI_MODEL_STATUS=""
AI_MODEL_TARGETS=()
AI_MODEL_SOURCE=""
# ai_model_missing: says why no model is connected, in the words that the Hub and its update screen read.
ai_model_missing() {
  AI_MODEL_STATUS="MISSING (${OAI_UNBOUND_CODE})"
  AI_MODEL_WARNING="$(openai_missing_message)"
}
AI_MODEL_WARNING=""

# Fills what lib/ai-model.sh needs from the installed resources.
prepare_ai_model_context() {
  local tags token
  REGION="${ACA_REGION:-$RG_LOCATION}"
  REGION="${REGION,,}" REGION="${REGION// /}"
  SUB_HASH="$(printf '%s' "$SUB_ID" | sha256sum | cut -c1-6)"
  tags="$(az group show -n "$RG" --query tags -o json 2>/dev/null </dev/null || true)"
  jq -e 'type == "object"' >/dev/null 2>&1 <<<"$tags" || tags='{}'
  # New resources carry the tags of the group, so a tag policy of the customer accepts them.
  AI_MODEL_TAGS="$(jq -c 'with_entries(select((.key | startswith("hidden-") or IN("fdai-installation-report", "fdai-ai-model")) | not))' <<<"$tags")"
  if [[ -z "$AI_MODEL_MODE" ]]; then
    AI_MODEL_MODE="$(jq -r --arg k "$FDAI_AI_MODEL_TAG" 'if .[$k] == "existing" then "existing" else "auto" end' <<<"$tags")"
  else
    AI_MODEL_CHOICE_GIVEN=1
  fi
  token="$(jq -r '.["fdai:region-token"] // empty' <<<"$tags")"
  AI_ACCOUNT_NAME="oai-fdai-${token:-$REGION}-${SUB_HASH}"
  OAI_RG="" OAI_NAME="" OAI_ID="" OAI_ENDPOINT="" OAI_DEPLOYMENT="" OAI_API_VERSION="2024-10-21"
}
AI_MODEL_CHOICE_GIVEN=0
AI_MODEL_TAGS='{}'
az_tags_json_for_component() { jq -c --arg c "$1" '. + {"fdai:component": $c}' <<<"$AI_MODEL_TAGS"; }
az_tag_args_for_component() { AZ_COMP_AAZ_TAG_CLI_ARGS=(--tags "$(az_tags_json_for_component "$1")"); }
shell_escape_single_quotes() { printf '%s' "${1//\'/\'\\\'\'}"; }

inspect_ai_model() {
  local comp cfg account deployment list mode gone=0 rc=0 FDAI_AZ_DEADLINE=$((SECONDS + FDAI_AI_MODEL_READ_SECS))
  if [[ "$SKIP_OPENAI_ACCESS" -ne 0 || "$SKIP_AI_MODEL" != "0" ]]; then AI_MODEL_STATUS="skipped"; return 0; fi
  if [[ "$AI_UNREADABLE" -eq 1 || "${#AI_APPS[@]}" -eq 0 ]]; then AI_MODEL_STATUS="not checked (the settings of the apps could not be read)"; return 0; fi
  prepare_ai_model_context

  # A model that the apps use can have been deleted since.
  for comp in "${ALL_COMPONENTS[@]}"; do
    account="${AI_ACCOUNTS[$comp]:-}"
    [[ -n "$account" ]] || continue
    deployment="$(jq -r '.deployment' <<<"${AI_APPS[$comp]}")"
    list="$(az cognitiveservices account deployment list -g "$(cut -d/ -f5 <<<"$account")" -n "${account##*/}" --subscription "$(cut -d/ -f3 <<<"$account")" -o json 2>/dev/null </dev/null || true)"
    jq -e 'type == "array"' >/dev/null 2>&1 <<<"$list" || continue
    if jq -e --arg d "$deployment" 'any(.[]; .name == $d)' >/dev/null <<<"$list"; then AI_MODEL_SOURCE="${AI_MODEL_SOURCE:-$comp}"; continue; fi
    if [[ "${account,,}" == "/subscriptions/${SUB_ID,,}/resourcegroups/${RG,,}/"* ]]; then
      AI_MODEL_TARGETS+=("$comp")
    else
      gone=1
      OPENAI_WARNINGS+=("${comp}: the model deployment '${deployment}' does not exist any more in the account ${account##*/}. Choose another one in the Console under Settings, AI models.")
    fi
  done
  AI_MODEL_TARGETS+=("${AI_UNBOUND[@]}")
  if [[ "${#AI_MODEL_TARGETS[@]}" -eq 0 ]]; then
    AI_MODEL_STATUS="exists; the connection from the apps is not tested"
    [[ "$gone" -eq 0 ]] || AI_MODEL_STATUS="MISSING (the chosen model was deleted)"
    return 0
  fi
  for comp in "${AI_MODEL_TARGETS[@]}"; do
    if [[ "${COMP_SELECTED[$comp]:-0}" != "1" ]]; then AI_MODEL_STATUS="not changed (${comp} has no model and is not part of this update)"; return 0; fi
  done

  if [[ -n "$AI_MODEL_SOURCE" ]]; then
    AI_MODEL_PLAN=share
    AI_MODEL_STATUS="WILL BE CONNECTED: ${AI_MODEL_TARGETS[*]} to the model that ${AI_MODEL_SOURCE} uses"
  elif [[ "${#AI_MODEL_TARGETS[@]}" -lt "${#AI_APPS[@]}" ]]; then
    # An app uses an endpoint whose account is not visible, for example a gateway. Only its owner can connect the others.
    AI_MODEL_STATUS="not changed"
    OPENAI_WARNINGS+=("Not connected to Azure OpenAI: ${AI_MODEL_TARGETS[*]}. Another app uses an endpoint whose account this run can't see. Connect the model in the Console under Settings, AI models.")
    return 0
  else
    if ! openai_network_of_installation "$AI_NETWORK_MODE"; then ai_model_missing; return 0; fi
    mode="$AI_MODEL_MODE"
    # In mode "existing" the search only reads.
    AI_MODEL_MODE=existing
    openai_unbound "" ""
    discover_openai_account
    AI_MODEL_MODE="$mode"
    if [[ -n "$OAI_ENDPOINT" ]]; then
      AI_MODEL_PLAN=connect
      AI_MODEL_STATUS="WILL BE CONNECTED: model '${OAI_DEPLOYMENT}' in account ${OAI_RG}/${OAI_NAME}"
    elif [[ "$mode" == "existing" || "$OAI_UNBOUND_CODE" == "unreadable" ]]; then
      ai_model_missing; return 0
    else
      AI_MODEL_PLAN=create
      AI_MODEL_STATUS="WILL BE CREATED: an Azure OpenAI account '${AI_ACCOUNT_NAME}' with one chat model (billed per token; disable with --ai-model existing)"
      if [[ "$NETWORK_MODE" != "public" && "$PRIVATE_DNS_MODE" == "existing" ]] && ! az network private-dns zone show -g "$PRIVATE_DNS_RG" -n "$(openai_private_dns_zone)" -o none >/dev/null 2>&1 </dev/null; then
        openai_unbound dns_zone "the private DNS zone '$(openai_private_dns_zone)' does not exist in resource group '${PRIVATE_DNS_RG}'. Create this zone there"
        ai_model_missing; return 0
      fi
      openai_model_candidates >/dev/null || rc=$?
      case "$rc" in
        3) openai_unbound region "region ${REGION} offers none of ${OAI_MODEL_PREFERENCE[*]}. Use a model in another region: create it, then connect it in the Console"; ai_model_missing; return 0 ;;
        4) openai_unbound quota "$(openai_quota_reason)"; ai_model_missing; return 0 ;;
      esac
      if openai_time_is_up; then openai_unbound network "the models of region ${REGION} could not be read"; ai_model_missing; return 0; fi
    fi
  fi
  AI_MODEL_PENDING=1
}
inspect_ai_model

# ---------------------------------------------------------------------------
# Step 2.8: Read-only comparison with the end of the last installation or update
# ---------------------------------------------------------------------------
WORKLOAD_SUBNET_ID=""
RESTORE_PENDING=0
inspect_manual_changes() {
  local _i targets=() record='{}' core="${APP_NAMES[core-control-plane]:-}" kept=() row code group_tags=""
  for _i in "${!T_COMP[@]}"; do targets+=("${T_NAME[$_i]}"); done
  if [[ "$RUNTIME" == "aca" ]]; then
    fdai_mc_inspect_aca "$RG" "$ACA_APPS_JSON" "${targets[*]}"
    WORKLOAD_SUBNET_ID="$(az_read containerapp env show --ids "$ACA_ENV_ID" --query properties.vnetConfiguration.infrastructureSubnetId -o tsv 2>/dev/null || true)"
    record="$(jq -c --arg n "$core" '.[] | select(.name == $n)' <<<"$ACA_APPS_JSON" | fdai_mc_recorded_network_aca)"
    group_tags="$(jq -r --arg n "$core" --arg t "$FDAI_BASELINE_GROUP_TAGS_TAG" '.[] | select(.name == $n) | .tags[$t] // ""' <<<"$ACA_APPS_JSON")"
  else
    fdai_mc_inspect_aks "$K8S_NAMESPACE" "${targets[*]}"
    WORKLOAD_SUBNET_ID="$(az aks show -g "$RG" -n "$AKS_CLUSTER" --query 'agentPoolProfiles[0].vnetSubnetId' -o tsv 2>/dev/null || true)"
    record="$(kubectl -n "$K8S_NAMESPACE" get configmap "$FDAI_BASELINE_CONFIGMAP" -o json 2>/dev/null | jq -c '.data["baseline.json"] | fromjson | {network, group_tags}' 2>/dev/null || true)"
    group_tags="$(jq -r '.group_tags // ""' <<<"${record:-"{}"}")"
    record="$(jq -c '.network // {}' <<<"${record:-"{}"}")"
  fi
  [[ "$WORKLOAD_SUBNET_ID" == /subscriptions/*/subnets/* ]] || WORKLOAD_SUBNET_ID=""
  fdai_mc_inspect_network "$WORKLOAD_SUBNET_ID" "${record:-"{}"}"
  fdai_mc_inspect_firewall
  fdai_mc_inspect_group "$SUB_ID" "$RG" "$group_tags"
  if [[ "$ACCEPT_NETWORK_CHANGES" -eq 1 ]]; then
    for row in "${FDAI_MANUAL_CHANGES[@]}"; do
      code="$(jq -r .code <<<"$row")"
      case "$code" in
        route_*|peering_*|endpoint_*|firewall_stopped) row="$(jq -c '.decision = "keep"' <<<"$row")" ;;
      esac
      kept+=("$row")
    done
    FDAI_MANUAL_CHANGES=("${kept[@]}")
  fi
  [[ "$(fdai_mc_count restore)" == "0" ]] || RESTORE_PENDING=1
}
inspect_manual_changes

echo ""
echo "=========================================================================="
echo " FDAI Console Update Plan"
echo "=========================================================================="
echo "  Resource Group   : ${RG} (${RUNTIME^^})"
echo "  Release Hub      : ${HUB_URL} (channel=${CHANNEL})"
echo "  Target Release   : ${RESOLVED_VERSION} (signature_verified=${SIGNATURE_VERIFIED})"
echo "  Source Registry  : ${SOURCE_REGISTRY}"
if [[ "$USE_DIRECT_PULL" -eq 1 ]]; then
  echo "  Delivery Mode    : direct anonymous pull (${EFFECTIVE_REGISTRY})"
else
  echo "  Delivery Mode    : digest import -> ${TARGET_ACR_NAME} (${TARGET_ACR_LOGIN})"
fi
echo "  Components       : ${SELECTED_COMPONENTS[*]:-}"
if [[ -n "${TARGET_DIGESTS[pg-migrator]:-}" ]]; then
  echo "  DB Migrator      : ${TARGET_REPOS[pg-migrator]}@${TARGET_DIGESTS[pg-migrator]}"
else
  echo "  DB Migrator      : none pinned (fail-closed unless --skip-migrations or --allow-unsigned)"
fi
if [[ "$CONSOLE_AUTH_ENABLED" -eq 1 ]]; then
  if [[ "${#AUTH_DRIFT_REASONS[@]}" -gt 0 ]]; then
    echo "  Auth / Easy Auth : REPAIR REQUIRED (${#AUTH_DRIFT_REASONS[@]} issue(s); app=${AUTH_APP_ID})"
  else
    echo "  Auth / Easy Auth : verified healthy (app=${AUTH_APP_ID})"
  fi
elif [[ "${#AUTH_DRIFT_REASONS[@]}" -gt 0 ]]; then
  echo "  Auth / Easy Auth : REPAIR REQUIRED (${#AUTH_DRIFT_REASONS[@]} issue(s))"
fi
echo "  Observer Access  : ${OBSERVER_ACCESS_STATUS}"
if [[ "$OBSERVER_ACCESS_PENDING" -eq 1 ]]; then
  for _op in "${OA_PLAN[@]}"; do echo "    - ${_op}"; done
fi
if [[ -n "$ACCOUNT_PHOTO_STATUS" ]]; then
  echo "  Account Photo    : ${ACCOUNT_PHOTO_STATUS}"
  if [[ "$ACCOUNT_PHOTO_STATUS" == "PERMISSION MISSING"* ]]; then
    echo "    An administrator who can consent to Microsoft Graph application permissions can run:"
    fdai_photo_grant_command "$ACCOUNT_PHOTO_PRINCIPAL" | sed 's/^/      /'
  fi
fi
[[ "$ICON_PATHS_PENDING" -eq 0 ]] || echo "  Open Pages       : the FDAI icon files, the Teams start page and the address for signed calls of other systems (${FDAI_CONSOLE_OPEN_PATHS[*]}) will open without a sign-in"
echo "  M365 Mail App    : ${MAIL_APP_STATUS}"
if [[ "$MAIL_APP_PENDING" -eq 1 ]]; then
  for _mp in "${MAIL_APP_PLAN[@]}"; do echo "    - ${_mp}"; done
fi
echo "  Mail Logic App   : ${MAIL_LOGIC_STATUS}"
if [[ "$MAIL_LOGIC_PENDING" -eq 1 ]]; then
  for _mp in "${MAIL_LOGIC_PLAN[@]}"; do echo "    - ${_mp}"; done
fi
echo "  Monitoring       : ${MONITORING_STATUS}"
echo "  Edition          : ${EDITION_STATUS}"
if [[ "$CONSOLE_INGRESS_IP_RESTRICTED" -eq 1 ]]; then
  echo "  Ingress IP Rules : ${CONSOLE_ALLOWED_IP_CIDRS:-<configured>} (clients outside these CIDRs receive HTTP 403)"
fi
echo "--------------------------------------------------------------------------"

for _i in "${!T_COMP[@]}"; do
  comp="${T_COMP[$_i]}"
  repo="${TARGET_REPOS[$comp]}"
  dg="${TARGET_DIGESTS[$comp]}"
  tgt_img="${TARGET_IMAGES[$comp]}"
  T_TGT_IMG[$_i]="$tgt_img"

  cur_img="${T_CUR_IMG[$_i]:-<unknown>}"
  cur_dg="$(extract_image_digest "${T_CUR_IMG[$_i]}")"
  cur_ver="$(extract_image_tag "${T_CUR_IMG[$_i]}")"
  app="${T_NAME[$_i]}"

  # Compare digest if currently digest-pinned, or resolve current tag digest in target ACR
  if [[ -z "$cur_dg" && -n "$cur_ver" && -n "$TARGET_ACR_NAME" && "$USE_DIRECT_PULL" -eq 0 ]]; then
    cur_dg="$(az acr manifest list-metadata -r "$TARGET_ACR_NAME" -n "$repo" -o json </dev/null 2>/dev/null \
      | jq -r --arg tag "$cur_ver" 'if type == "array" then ([.[] | select((.tags // []) | index($tag) != null)][0].digest // empty) else empty end' 2>/dev/null || true)"
  fi
  # Reverse-resolve SemVer from catalog when workload is already digest-pinned (no tag) so downgrade guard stays active
  if [[ -z "$cur_ver" && -n "$cur_dg" && -n "${EXPORT_TMP:-}" && -f "${EXPORT_TMP:-}" ]]; then
    cur_ver="$(jq -r --arg comp "$comp" --arg dg "$cur_dg" '
      [.releases[]?
        | .id as $rid
        | select((.recalled_at // null) == null and (($rid // "") | test("^[0-9]+\\.[0-9]+\\.[0-9]+")))
        | ((.manifest // "{}") | fromjson? // {}) as $m
        | select(
            any(($m.images[]?, $m.optional_images[]?); .component == $comp and ((.image_digest // .digest // "") == $dg))
          )
        | $rid
      ]
      | sort_by(ltrimstr("v") | ltrimstr("V") | split("-")[0] | split(".") | map(tonumber? // 0))
      | last // empty
    ' "$EXPORT_TMP" 2>/dev/null || true)"
  fi
  # The catalog no longer lists every older release, but the last run recorded what it installed.
  if [[ -z "$cur_ver" ]]; then
    if [[ "$RUNTIME" == "aca" ]]; then cur_ver="$(fdai_mc_recorded_version "$app" "$ACA_APPS_JSON")"; else cur_ver="$(fdai_mc_recorded_version "$app")"; fi
  fi

  status="UPDATE"
  if [[ "$cur_img" == "$tgt_img" || ( -n "$cur_dg" && "$cur_dg" == "$dg" ) ]]; then
    status="UP-TO-DATE"
  else
    ALL_ALREADY_CURRENT=0
  fi

  if [[ "$status" != "UP-TO-DATE" && "$cur_ver" =~ ^v?[0-9]+\.[0-9]+\.[0-9]+ ]]; then
    cmp="$(semver_compare "$RESOLVED_VERSION" "$cur_ver")"
    if [[ "$cmp" == "-1" ]]; then
      DOWNGRADE_DETECTED=1
      status="DOWNGRADE"
    fi
  fi

  printf '  %-20s [%s]\n' "$comp" "$status"
  printf '    workload : %s%s\n' "$app" "$([[ "${T_KIND[$_i]}" != "app" && "${T_KIND[$_i]}" != "deploy" ]] && printf ' (%s)' "${T_KIND[$_i]}")"
  printf '    version  : %s -> %s\n' "${cur_ver:-unknown}" "$RESOLVED_VERSION"
  printf '    current  : %s\n' "$cur_img"
  printf '    target   : %s\n' "$tgt_img"
done
if [[ "${#AUTH_DRIFT_REASONS[@]}" -gt 0 ]]; then
  echo "--------------------------------------------------------------------------"
  echo "  Auth / Easy Auth issues detected (will auto-repair unless --skip-auth-repair):"
  for _ar in "${AUTH_DRIFT_REASONS[@]}"; do
    echo "    - ${_ar}"
  done
fi
if [[ "${#AUTH_WARNINGS[@]}" -gt 0 ]]; then
  echo "--------------------------------------------------------------------------"
  echo "  Auth / Config warnings:"
  for _aw in "${AUTH_WARNINGS[@]}"; do
    echo "    - ${_aw}"
  done
  if [[ -n "${AUTH_OWNER_HANDOFF_CLI:-}" ]]; then
    echo "    Assign Owner role CLI:"
    echo "      ${AUTH_OWNER_HANDOFF_CLI}"
  fi
fi
if [[ "$SKIP_OPENAI_ACCESS" -eq 0 ]]; then
  echo "--------------------------------------------------------------------------"
  echo "  AI model: ${AI_MODEL_STATUS}"
  [[ -z "$AI_MODEL_WARNING" ]] || echo "    - ${AI_MODEL_WARNING}"
  echo "  Azure OpenAI access: ${OPENAI_VERIFIED} app(s) verified, ${#OPENAI_GRANTS[@]} role(s) missing, ${#OPENAI_WARNINGS[@]} warning(s)"
  for _og in "${OPENAI_GRANTS[@]}"; do
    IFS='|' read -r _og_comp _og_principal _og_account <<<"$_og"
    echo "    - ${_og_comp}: will grant '${FDAI_OPENAI_ROLE}' to identity ${_og_principal} on ${_og_account} (disable with --skip-openai-access)"
  done
  for _ow in "${OPENAI_WARNINGS[@]}"; do
    echo "    - ${_ow}"
  done
fi
echo "--------------------------------------------------------------------------"
if [[ "${#FDAI_MANUAL_CHANGES[@]}" -gt 0 ]]; then
  echo "  Changes made by hand since the last installation or update:"
  fdai_mc_print
else
  echo "  Changes made by hand since the last installation or update: none found"
fi
if [[ "${#SKEW_ITEMS[@]}" -gt 0 ]]; then
  echo "--------------------------------------------------------------------------"
  echo "  Version skew after update:"
  for _s in "${SKEW_ITEMS[@]}"; do
    echo "    - ${_s}"
  done
fi
echo "=========================================================================="

if [[ "$DOWNGRADE_DETECTED" -eq 1 && "$ALLOW_ROLLBACK" -ne 1 ]]; then
  echo "ERROR: target release '${RESOLVED_VERSION}' is older than the currently running version." >&2
  echo "       Re-run with --allow-rollback if a downgrade is intentional." >&2
  exit 3
fi

_stops="$(fdai_mc_count stop)"
if [[ "$_stops" != "0" ]]; then
  if [[ "${FDAI_MANUAL_CHANGES[*]}" == *'"firewall_stopped"'* ]]; then
    echo "ERROR: the firewall ${MC_NET_HOP} does not run, so the update cannot get its images. Nothing was changed. Start it as the plan shows, wait two minutes, then start again." >&2
    exit 3
  fi
  echo "ERROR: ${_stops} change(s) made by hand would make this update fail, so nothing was changed. Repair what the plan marks with STOP, then start the update again." >&2
  if [[ "$(printf '%s\n' "${FDAI_MANUAL_CHANGES[@]}" | jq -s 'any(.[]; .decision == "stop" and (.code | test("^(route|peering|endpoint)_")))')" == "true" ]]; then
    echo "       If the network was changed on purpose, run the update with --accept-network-changes." >&2
  fi
  exit 3
fi

if [[ "${#SKEW_ITEMS[@]}" -gt 0 ]]; then
  if [[ "$ALLOW_SKEW" -ne 1 ]]; then
    echo "ERROR: this update would leave ${#SKEW_ITEMS[@]} FDAI workload(s) on a different release than '${RESOLVED_VERSION}' (old images against a new schema)." >&2
    echo "       Update all components (omit --only) or re-run with --allow-skew to accept the skew explicitly." >&2
    exit 3
  fi
  echo "[update-console-azure] WARNING: --allow-skew: proceeding with ${#SKEW_ITEMS[@]} workload(s) left on other releases." >&2
fi

# Reports the version that the Console runs now. A run that leaves the Console out proves no version.
report_installation() {
  [[ " ${T_COMP[*]} " == *" console-v1 "* ]] || return 0
  fdai_installation_report_send update-console-azure "$HUB_URL" "$SUB_ID" "$RG" "${ACA_REGION:-$RG_LOCATION}" "$RESOLVED_VERSION" update
  fdai_installation_status_after update-console-azure "$HUB_URL" "${STATUS_SOURCE[@]}" "${ROLLOUT_BEGAN:-}"
}
self_hosted_backup_command() {
  # self_hosted_backup_command <dsn> <host>: prints a command that backs up a database of the installation
  # itself by hand. The file has a name of its own, so the backup of the update does not replace it.
  local dsn="$1" host="$2" rest user db dump
  rest="${dsn#*://}"; user="${rest%%:*}"
  db="${rest#*@}"; db="${db#*/}"; db="${db%%\?*}"
  [[ "$user" =~ ^[A-Za-z0-9_-]+$ && "$db" =~ ^[A-Za-z0-9_-]+$ ]] || return 0
  dump="pg_dump -U ${user} -d ${db} -Fc -f /var/lib/postgresql/data/fdai-manual.dump"
  if [[ "$RUNTIME" == "aca" && ( "$host" != *.* || "$host" == *.azurecontainerapps.io ) ]]; then
    echo "az containerapp exec -g ${RG} -n ${host%%.*} --command \"${dump}\""
  elif [[ "$RUNTIME" == "aks" && "${host%%.*}" == "fdai-postgres" ]]; then
    echo "kubectl -n ${K8S_NAMESPACE} exec fdai-postgres-0 -- ${dump}"
  fi
}

# print_final_state: what runs now, one line per app and job. The Hub puts it into the report of the run.
print_final_state() {
  local rows='[]'
  REPORT_STATE_ON_EXIT=0
  if [[ "$RUNTIME" == "aca" ]]; then
    rows="$(timeout 25 az containerapp list -g "$RG" --subscription "$SUB_ID" -o json 2>/dev/null)" || rows='[]'
    rows="$(apps_with_running_images "${rows:-[]}" || printf '%s' "${rows:-[]}")"
    rows="$(jq -c '[.[]? | . as $a | .properties as $p | {name: .name,
        ok: (($p.runningStatus // "Running") == "Running" and $p.provisioningState == "Succeeded" and $p.latestRevisionName == $p.latestReadyRevisionName),
        image: ($p.template.containers[0].image // ""), extra: "revision \($p.latestRevisionName // "none")\(if $p.latestRevisionName != $p.latestReadyRevisionName then ", which is not ready (ready: \($p.latestReadyRevisionName // "none"))" else "" end), \($p.runningStatus // "state unknown"), replicas \($p.template.scale.minReplicas // 0)-\($p.template.scale.maxReplicas // 10)"}]' <<<"$rows" 2>/dev/null)" || rows='[]'
  else
    rows="$(kubectl -n "$K8S_NAMESPACE" get deployments --request-timeout=30s -o json 2>/dev/null | jq -c '[.items[]? | {name: .metadata.name,
        ok: ((.status.availableReplicas // 0) == (.spec.replicas // 1)), image: (.spec.template.spec.containers[0].image // ""),
        extra: "replicas \(.status.availableReplicas // 0) of \(.spec.replicas // 1) ready"}]' 2>/dev/null)" || rows='[]'
  fi
  jq -cr --arg v "$RESOLVED_VERSION" --arg targets "$(printf '%s ' "${T_TGT_IMG[@]}")" '.[] | .image as $i
    | {group: "apps", name, state: (if .ok then "ok" else "not ready" end),
       detail: "\(if ($targets | split(" ") | index($i)) != null then "version \($v)" else "other image" end), \($i | split("/") | last | .[0:90]), \(.extra)"}
    | "FDAI_RUN_FACT_JSON=" + tojson' <<<"${rows:-[]}" 2>/dev/null || true
}

record_baseline() {
  local ns=""
  [[ "$RUNTIME" != "aks" ]] || ns="$K8S_NAMESPACE"
  fdai_baseline_record update-console-azure "$SUB_ID" "$RG" "$RESOLVED_VERSION" "$WORKLOAD_SUBNET_ID" "$ns" "${T_NAME[*]}"
}

AUTH_REPAIR_PENDING=0
if [[ "$SKIP_AUTH_REPAIR" -eq 0 && ( "$AUTH_SECRET_NEEDS_REPAIR" -eq 1 || "$AUTH_APP_NEEDS_PATCH" -eq 1 ) ]]; then
  AUTH_REPAIR_PENDING=1
fi

if [[ "$ALL_ALREADY_CURRENT" -eq 1 && "$AUTH_REPAIR_PENDING" -eq 0 && "$OBSERVER_ACCESS_PENDING" -eq 0 && "$MONITORING_PENDING" -eq 0 && "$EDITION_PENDING" -eq 0 && "$MAIL_APP_PENDING" -eq 0 && "$MAIL_LOGIC_PENDING" -eq 0 && "$AI_MODEL_PENDING" -eq 0 && "$RESTORE_PENDING" -eq 0 && "${#OPENAI_GRANTS[@]}" -eq 0 ]]; then
  print_monitoring_warning
  print_access_warnings
  echo "[update-console-azure] All selected components are already running release '${RESOLVED_VERSION}'. No changes needed."
  if [[ "$DRY_RUN" -ne 1 ]]; then
    record_baseline
    print_final_state
    fdai_installation_report_remember update-console-azure "$SUB_ID" "$RG"
    report_installation
  fi
  exit 0
fi

if [[ "$DRY_RUN" -eq 1 ]]; then
  update_stage ""
  print_monitoring_warning
  [[ -z "$AUTH_APP_WARNING" ]] || echo "[update-console-azure] WARNING: ${AUTH_APP_WARNING}" >&2
  [[ -z "$AUTH_SECRET_WARNING" ]] || echo "[update-console-azure] WARNING: ${AUTH_SECRET_WARNING}" >&2
  if [[ "$ALL_ALREADY_CURRENT" -eq 1 && "$AUTH_REPAIR_PENDING" -eq 1 ]]; then
    echo "[update-console-azure] DRY-RUN complete (images already current; auth repair required). No Azure resources were modified."
  elif [[ "$ALL_ALREADY_CURRENT" -eq 1 ]]; then
    echo "[update-console-azure] DRY-RUN complete (images already current; $(if [[ "$OBSERVER_ACCESS_PENDING" -eq 1 ]]; then echo "observer access update"; elif [[ "$MONITORING_PENDING" -eq 1 ]]; then echo "mandatory monitoring change"; elif [[ "$EDITION_PENDING" -eq 1 ]]; then echo "edition change"; elif [[ "$MAIL_APP_PENDING" -eq 1 ]]; then echo "Microsoft 365 mail app"; elif [[ "$MAIL_LOGIC_PENDING" -eq 1 ]]; then echo "mail Logic App"; elif [[ "$AI_MODEL_PENDING" -eq 1 ]]; then echo "AI model"; elif [[ "$RESTORE_PENDING" -eq 1 ]]; then echo "start of a stopped app"; else echo "Azure OpenAI access"; fi) required). No Azure resources were modified."
  else
    preview_pull
    preview_database
    if [[ "$CHECK_DATABASE" -eq 1 && -n "$MIGRATOR_IMAGE_REF" ]]; then
      echo "[update-console-azure] DRY-RUN complete, including the database check. No app and no stored data was changed; the registry keeps the migrator image that the update needs."
    elif [[ "$CHECK_PULL" -eq 1 && "$RUNTIME" == "aca" ]]; then
      echo "[update-console-azure] DRY-RUN complete, including the network of the apps. No app and no stored data was changed; the job of the check was deleted."
    else
      echo "[update-console-azure] DRY-RUN complete. No Azure resources were modified."
    fi
  fi
  exit 0
fi

if [[ "$AUTO_YES" -ne 1 ]]; then
  if [[ -t 0 ]]; then
    printf 'Proceed with updating %s to release %s? [y/N]: ' "$RG" "$RESOLVED_VERSION"
    read -r confirm
    if [[ ! "${confirm,,}" =~ ^(y|yes)$ ]]; then
      echo "[update-console-azure] Aborted by user."
      exit 0
    fi
  else
    echo "ERROR: non-interactive shell requires --yes to apply updates (or --dry-run to preview)." >&2
    exit 2
  fi
fi

fdai_installation_report_remember update-console-azure "$SUB_ID" "$RG"
[[ "$AI_MODEL_CHOICE_GIVEN" -eq 0 ]] || fdai_ai_model_remember "$AI_MODEL_MODE"
# Role grants are independent of the rollout, so they come first and are kept if the rollout rolls back.
grant_openai_access
if [[ "$ALL_ALREADY_CURRENT" -eq 1 && "$AUTH_REPAIR_PENDING" -eq 0 && "$OBSERVER_ACCESS_PENDING" -eq 0 && "$MONITORING_PENDING" -eq 0 && "$EDITION_PENDING" -eq 0 && "$MAIL_APP_PENDING" -eq 0 && "$MAIL_LOGIC_PENDING" -eq 0 && "$AI_MODEL_PENDING" -eq 0 && "$RESTORE_PENDING" -eq 0 ]]; then
  print_monitoring_warning
  print_access_warnings
  record_baseline
  print_final_state
  echo "[update-console-azure] All selected components are already running release '${RESOLVED_VERSION}'. Only Azure OpenAI access was processed."
  report_installation
  exit 0
fi

# Persist the rollback snapshot (0600) BEFORE any workload mutation; `--rollback <file>` replays it later.
SNAPSHOT_TS="$(date -u +%Y%m%dT%H%M%SZ)"
SNAPSHOT_FILE="${SNAPSHOT_DIR}/${SNAPSHOT_TS}.json"
_sfx=1
while [[ -e "$SNAPSHOT_FILE" ]]; do
  SNAPSHOT_FILE="${SNAPSHOT_DIR}/${SNAPSHOT_TS}-${_sfx}.json"
  _sfx=$((_sfx + 1))
done
(
  umask 077
  jq -n --arg rg "$RG" --arg sub "$SUB_ID" --arg rt "$RUNTIME" --arg ns "$K8S_NAMESPACE" \
    --arg cluster "${AKS_CLUSTER:-}" --arg ver "$RESOLVED_VERSION" --arg ts "$SNAPSHOT_TS" \
    '{schema:"fdai.update-snapshot.v1", created_at:$ts, resource_group:$rg, subscription_id:$sub,
      runtime:$rt, namespace:$ns, aks_cluster:$cluster, target_release:$ver,
      pitr_restore_point:"", database_server:"", pre_migration_dump:"", entries:[]}' > "$SNAPSHOT_FILE"
)
chmod 600 "$SNAPSHOT_FILE"
for _i in "${!T_COMP[@]}"; do
  jq --arg c "${T_COMP[$_i]}" --arg k "${T_KIND[$_i]}" --arg n "${T_NAME[$_i]}" --arg cn "${T_CONTAINER[$_i]}" \
    --arg img "${T_CUR_IMG[$_i]}" --arg rev "${T_PREV_REV[$_i]}" --arg mode "${T_MODE[$_i]}" --arg tgt "${T_TGT_IMG[$_i]}" \
    '.entries += [{component:$c, kind:$k, name:$n, container:$cn, image:$img, revision:$rev, revisions_mode:$mode, target_image:$tgt}]' \
    "$SNAPSHOT_FILE" > "${SNAPSHOT_FILE}.tmp"
  mv "${SNAPSHOT_FILE}.tmp" "$SNAPSHOT_FILE"
  chmod 600 "$SNAPSHOT_FILE"
done
echo "[update-console-azure] Rollback snapshot saved: ${SNAPSHOT_FILE} (restore with --rollback ${SNAPSHOT_FILE})"

snapshot_set() { snapshot_note "$SNAPSHOT_FILE" "$1" "$2"; }
# The version to go back to. Apps with different versions have no common name.
snapshot_set from_release "$(printf '%s\n' "${CURRENT_VERSIONS[@]}" | sort -u | awk 'NF { n++; v = $0 } END { if (n == 1) print v }')"

# Unique release components to import (ordered as rollout)
IMPORT_COMPONENTS=()
declare -A _IMPORT_SEEN=()
for _i in "${!T_COMP[@]}"; do
  if [[ "${_IMPORT_SEEN[${T_COMP[$_i]}]:-0}" != "1" ]]; then
    _IMPORT_SEEN["${T_COMP[$_i]}"]=1
    IMPORT_COMPONENTS+=("${T_COMP[$_i]}")
  fi
done

# Starts what a person stopped: a database must run before the migrations, and an app that already has the
# new image gets no new revision that would start it.
restore_stopped_workloads() {
  local row code name rev attempt state db first=() rest=()
  [[ "$RESTORE_PENDING" -eq 1 ]] || return 0
  # The other apps do not become ready without their database, so it starts first.
  db="$(database_host_of "$(read_db_url 2>/dev/null || true)")"
  for row in "${FDAI_MANUAL_CHANGES[@]}"; do
    if [[ -n "$db" && "$(jq -r .name <<<"$row")" == "${db%%.*}" ]]; then first+=("$row"); else rest+=("$row"); fi
  done
  for row in "${first[@]}" "${rest[@]}"; do
    [[ "$(jq -r .decision <<<"$row")" == "restore" ]] || continue
    code="$(jq -r .code <<<"$row")" name="$(jq -r .name <<<"$row")" rev="$(jq -r .subject <<<"$row")"
    if [[ "$code" == "app_stopped" ]]; then
      echo "[update-console-azure] Starting ${name}, which was stopped..."
      az_retry rest --method POST --uri "$(start_app_url "$name")" -o none || return 1
      state=""
      for attempt in $(seq 1 "${FDAI_ACA_READBACK_MAX_ATTEMPTS:-36}"); do
        state="$(az containerapp show -g "$RG" -n "$name" --query '[properties.runningStatus, properties.provisioningState]' -o json 2>/dev/null | jq -r 'join(" ")' 2>/dev/null || true)"
        [[ "$state" != "Running Succeeded" ]] || break
        sleep "${FDAI_ACA_READBACK_INTERVAL_SECS:-5}"
      done
      [[ "$state" == "Running Succeeded" ]] || { echo "ERROR: ${name} did not start again (state: ${state:-unknown}). If this installation reaches the internet through a firewall, check that the firewall runs." >&2; return 1; }
    else
      echo "[update-console-azure] Starting revision ${rev} of ${name}, which was stopped..."
      az_retry containerapp revision activate -g "$RG" -n "$name" --revision "$rev" -o none || return 1
    fi
    echo "[update-console-azure] Verified: ${name} was started again."
  done
}

REPORT_STATE_ON_EXIT=1
update_stage images
if ! restore_stopped_workloads; then
  echo "ERROR: a stopped app could not be started. No image and no database was changed." >&2
  exit 1
fi

# ---------------------------------------------------------------------------
# Step 4: Digest-pinned ACR import (anonymous-pull compatible across tenants)
# ---------------------------------------------------------------------------
if [[ "$ALL_ALREADY_CURRENT" -eq 1 ]]; then
  echo "[update-console-azure] All workload images are already on release '${RESOLVED_VERSION}'; skipping ACR import and proceeding to auth repair & verification."
elif [[ "$USE_DIRECT_PULL" -eq 0 ]]; then
  for comp in "${IMPORT_COMPONENTS[@]}"; do
    repo="${TARGET_REPOS[$comp]}"
    dg="${TARGET_DIGESTS[$comp]}"
    echo "[update-console-azure] Importing ${SOURCE_REGISTRY}/${repo}@${dg} -> ${TARGET_ACR_NAME}/${repo}:${RESOLVED_VERSION}..."
    # Using FQDN --source without --registry enables cross-tenant anonymous pull when source ACR allows it.
    if ! az acr import -n "$TARGET_ACR_NAME" \
      --source "${SOURCE_REGISTRY}/${repo}@${dg}" \
      -t "${repo}:${RESOLVED_VERSION}" \
      --force -o none; then
      echo "ERROR: failed to import ${SOURCE_REGISTRY}/${repo}@${dg} into ACR '${TARGET_ACR_NAME}' (no silent source fallback)." >&2
      import_failed_hint
      exit 1
    fi
  done

  [[ "$SKIP_MIGRATIONS" -eq 1 ]] || prepare_migrator_image
  fdai_copy_image_signatures update-console-azure "$TARGET_ACR_NAME" "$SOURCE_REGISTRY" "${SIGNED_IMAGES[@]}"
  # An update keeps the database image. An earlier installation can have copied it without its signature.
  if [[ "$(installed_database_image)" == "${TARGET_ACR_LOGIN}/fdai-pgvector"[:@]* ]]; then
    fdai_copy_database_image_signature update-console-azure "$RESOLVED_VERSION" "$TARGET_ACR_NAME" "$SOURCE_REGISTRY"
  fi
else
  # Direct anonymous pull mode
  [[ "$SKIP_MIGRATIONS" -eq 1 ]] || prepare_migrator_image
fi

# A database that changed before the apps can get their images would leave old apps on a new structure.
if [[ "$RUNTIME" == "aca" && "$ALL_ALREADY_CURRENT" -eq 0 ]]; then
  PULL_IMAGES=()
  for _i in "${!T_COMP[@]}"; do PULL_IMAGES+=("${T_TGT_IMG[$_i]}"); done
  [[ -z "$MIGRATOR_IMAGE_REF" || "$SKIP_MIGRATIONS" -eq 1 ]] || PULL_IMAGES+=("$MIGRATOR_IMAGE_REF")
  if fdai_pull_possible "${PULL_IMAGES[0]}" && ! fdai_pull_check images "${PULL_IMAGES[@]}"; then
    echo "ERROR: Azure could not get the new images through the network of the apps. No app and no database was changed." >&2
    exit 1
  fi
fi

update_stage database
if [[ "$ALL_ALREADY_CURRENT" -eq 1 ]]; then
  echo "[update-console-azure] Skipping DB migrations (workload images already on release '${RESOLVED_VERSION}')."
elif [[ "$SKIP_MIGRATIONS" -eq 0 ]]; then
  if [[ -n "$MIGRATOR_IMAGE_REF" ]]; then
    record_db_restore_point
    snapshot_database_job
    run_database_job update
    snapshot_return_point
  else
    echo "[update-console-azure] NOTE: release '${RESOLVED_VERSION}' has no prebuilt fdai-pg-migrator image; skipping automated DB migration."
  fi
else
  echo "[update-console-azure] Skipping DB migrations (--skip-migrations)."
fi

# ---------------------------------------------------------------------------
# Step 6: Sequential rollout + independent readback + verified automatic rollback
# ---------------------------------------------------------------------------
UPDATED_IDX=()

rollback_updated_components() {
  [[ "${#UPDATED_IDX[@]}" -gt 0 ]] || return 0
  local names=() i
  for i in "${UPDATED_IDX[@]}"; do names+=("${T_COMP[$i]}"); done
  echo "[update-console-azure] ROLLBACK: restoring previous images for: ${names[*]}..." >&2
  if ! AUTOMATIC_ROLLBACK=1 perform_rollback "${UPDATED_IDX[@]}"; then
    echo "ERROR: automatic rollback could not be verified; re-run with --rollback ${SNAPSHOT_FILE} after fixing the cause." >&2
    exit "$EXIT_ROLLBACK_UNVERIFIED"
  fi
}

verify_component_readback() {
  local comp="$1" i
  for i in "${!T_COMP[@]}"; do
    if [[ "${T_COMP[$i]}" == "$comp" ]]; then
      verify_workload_readback "${T_KIND[$i]}" "${T_NAME[$i]}" "${T_TGT_IMG[$i]}" "$comp" || return 1
    fi
  done
}

repair_aca_auth_if_needed() {
  [[ "$RUNTIME" == "aca" && "$SKIP_AUTH_REPAIR" -eq 0 ]] || return 0
  [[ "$AUTH_APP_NEEDS_PATCH" -eq 1 || "$AUTH_SECRET_NEEDS_REPAIR" -eq 1 ]] || return 0

  local con_app="${APP_NAMES[console-v1]:-}"
  [[ -n "$con_app" && -n "$AUTH_APP_ID" ]] || return 0
  echo "[update-console-azure] Repairing Easy Auth / Entra ID login configuration for '${con_app}' (app=${AUTH_APP_ID})..."

  # 1. Add what is missing to the Entra app. The sign-in worked this way before the update too, so a
  # missing right never fails the update: the warning gives the administrator the command.
  if [[ "$AUTH_APP_NEEDS_PATCH" -eq 1 && -n "$AUTH_OBJ_ID" ]]; then
    local app_json patch_file patch_err="" patch_rc=1
    patch_file="$(mktemp /tmp/.fdai-update-entra-XXXXXX.json)"
    TEMP_FILES+=("$patch_file")
    # A failed read must not become an empty list: the patch would then remove the existing addresses.
    if app_json="$(az ad app show --id "$AUTH_APP_ID" -o json 2>/dev/null)" \
      && jq -e '(.id // "") != ""' <<<"$app_json" >/dev/null 2>&1 \
      && jq -c --argjson add "$(build_expected_console_redirects_json)" "$ENTRA_SIGN_IN_JQ" <<<"$app_json" > "$patch_file"; then
      patch_rc=0
      patch_err="$(az rest --method PATCH --uri "${FDAI_GRAPH_ENDPOINT}/v1.0/applications/${AUTH_OBJ_ID}" \
        --headers "Content-Type=application/json" --body "@${patch_file}" -o none 2>&1)" || patch_rc=$?
    fi
    rm -f "$patch_file"
    if [[ "$patch_rc" -eq 0 ]]; then
      echo "[update-console-azure] Patched Entra app ${AUTH_APP_ID} (enableIdTokenIssuance=true, redirectUris synced)."
    else
      [[ -z "$patch_err" ]] || printf '%s\n' "$patch_err" | tail -n 3 | cut -c1-400 >&2
      AUTH_APP_WARNING="the sign-in app could not be changed, so its missing sign-in addresses were not added and turning on logs in the Console can fail at the sign-in. An Entra administrator can run: $(entra_sign_in_admin_command)"
    fi
  fi

  # 2. Rotate corrupted/expired Easy Auth client secret (strictly separating stdout & stderr!)
  if [[ "$AUTH_SECRET_NEEDS_REPAIR" -eq 1 ]]; then
    local new_secret="" cred_rc=1 cred_err_file cred_err="" _attempt
    cred_err_file="$(mktemp /tmp/.fdai-update-cred-err-XXXXXX)"
    TEMP_FILES+=("$cred_err_file")
    for _attempt in 1 2 3 4 5; do
      : > "$cred_err_file"
      set +e
      new_secret="$(az ad app credential reset --id "$AUTH_APP_ID" \
        --display-name "aca-easy-auth-${ACA_REGION:-${RG_LOCATION:-azure}}" \
        --years 1 --query password -o tsv 2>"$cred_err_file")"
      cred_rc=$?
      set -e
      new_secret="${new_secret%$'\r'}"
      cred_err="$(cat "$cred_err_file" 2>/dev/null || true)"
      if [[ "$cred_rc" -eq 0 && -n "$new_secret" ]]; then
        break
      fi
      if [[ "$cred_err" == *"concurrent requests"* || "$cred_err" == *"TooManyRequests"* || "$cred_err" == *"throttl"* ]]; then
        sleep 4
        continue
      fi
      break
    done
    rm -f "$cred_err_file"
    if [[ "$cred_rc" -ne 0 || -z "$new_secret" ]]; then
      # The sign-in was already broken before this update, so going back to the old version would not help.
      printf '%s\n' "$cred_err" | tail -n 3 | cut -c1-400 >&2
      AUTH_SECRET_WARNING="the client secret of the Console sign-in is no longer valid and this account could not create a new one, so nobody can sign in to the Console. The update itself continues. An Entra administrator or the owner of the app can renew it: $(entra_secret_admin_command)"
      return 0
    fi

    # Wait for Entra secret propagation before updating ACA secret
    if [[ -n "$AUTH_TENANT_ID" ]]; then
      local _sw _vrc=0 _valid=0
      for _sw in $(seq 1 "${FDAI_ENTRA_SECRET_PROPAGATION_ATTEMPTS:-10}"); do
        _vrc=0
        fdai_validate_entra_client_secret "$AUTH_APP_ID" "$AUTH_TENANT_ID" "$new_secret" || _vrc=$?
        if [[ "$_vrc" -eq 0 || "$_vrc" -eq 2 ]]; then
          _valid=1
          break
        fi
        sleep "${FDAI_ENTRA_SECRET_PROPAGATION_INTERVAL:-3}"
      done
      if [[ "$_valid" -ne 1 ]]; then
        echo "[update-console-azure] WARNING: newly created Entra client secret has not propagated yet; proceeding with ACA secret upsert." >&2
      fi
    fi

    # Upsert secret via ARM listSecrets + PATCH stdin (zero argv secrets)
    local con_app_url="${ARM}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${con_app}?api-version=2025-01-01"
    local con_list_url="${ARM}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${con_app}/listSecrets?api-version=2025-01-01"
    local existing_secrets
    if ! existing_secrets="$(az rest --method POST --uri "$con_list_url" --query 'value' -o json 2>/dev/null)" \
      || ! jq -e 'type == "array"' <<<"$existing_secrets" >/dev/null 2>&1; then
      unset new_secret
      echo "ERROR: could not read existing secrets on '${con_app}' via listSecrets before repairing Easy Auth secret." >&2
      return 1
    fi
    local kv_ref
    kv_ref="$(jq -c --arg sname "$AUTH_SECRET_NAME" '[.[] | select(.name == $sname and (.keyVaultUrl // "") != "")]' <<<"$existing_secrets")"
    existing_secrets="$(fdai_kv_strip_ref_values <<<"$existing_secrets")"
    if [[ "$kv_ref" != "[]" ]]; then
      # Store the new secret in Key Vault; writing the same reference again makes the app read it now.
      if ! fdai_kv_load_from_refs "$(jq -c '{properties:{configuration:{secrets:.}}}' <<<"$kv_ref")" \
        || ! printf '%s' "$new_secret" | fdai_kv_put_secret "$(jq -r '.[0].keyVaultUrl | sub("^https://[^/]+/secrets/"; "") | sub("/.*$"; "")' <<<"$kv_ref")" \
        || ! fdai_aca_patch_secrets "/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${con_app}" "$existing_secrets"; then
        unset new_secret existing_secrets
        AUTH_SECRET_WARNING="the client secret of the Console sign-in is no longer valid and the new one could not be stored in the Key Vault, so nobody can sign in to the Console. The update itself continues. An administrator who may write secrets there can run: $(entra_secret_admin_command)"
        return 0
      fi
    else
      jq -cn --argjson existing "$existing_secrets" --arg sname "$AUTH_SECRET_NAME" --rawfile esec /dev/fd/3 '
        {properties: {configuration: {secrets: (
          [$existing[] | select(.name != $sname)]
          + [{name: $sname, value: $esec}]
        )}}}' 3< <(printf '%s' "$new_secret") \
        | az rest --method PATCH --uri "$con_app_url" --body @/dev/stdin --headers "Content-Type=application/json" -o none
    fi
    unset new_secret existing_secrets

    # Wait for provisioning and secret visibility, then restart active revision so Easy Auth picks up the clean secret
    local _w _prov _sready=0
    for _w in $(seq 1 "${FDAI_AUTH_SECRET_WAIT_ATTEMPTS:-24}"); do
      _prov="$(az containerapp show -g "$RG" -n "$con_app" --query properties.provisioningState -o tsv 2>/dev/null || echo InProgress)"
      if [[ "$_prov" == "Succeeded" ]] \
        && az rest --method POST --uri "$con_list_url" --query 'value[].name' -o tsv 2>/dev/null | grep -qx "$AUTH_SECRET_NAME"; then
        _sready=1
        break
      fi
      sleep "${FDAI_AUTH_SECRET_WAIT_INTERVAL:-3}"
    done
    if [[ "$_sready" -ne 1 ]]; then
      echo "ERROR: repaired Easy Auth secret '${AUTH_SECRET_NAME}' did not settle on '${con_app}'." >&2
      return 1
    fi

    local active_rev
    active_rev="$(az containerapp show -g "$RG" -n "$con_app" --query properties.latestReadyRevisionName -o tsv 2>/dev/null || true)"
    [[ -z "$active_rev" ]] && active_rev="$(az containerapp show -g "$RG" -n "$con_app" --query properties.latestRevisionName -o tsv 2>/dev/null || true)"
    if [[ -n "$active_rev" ]]; then
      az containerapp revision restart -g "$RG" -n "$con_app" --revision "$active_rev" -o none 2>/dev/null || true
    fi
    echo "[update-console-azure] Repaired Easy Auth secret '${AUTH_SECRET_NAME}' on '${con_app}' and restarted active revision."
  fi

  echo "[update-console-azure] Easy Auth / Entra ID repair completed for '${con_app}'."
  return 0
}

probe_https_health() {
  local fqdn="$1"
  if [[ "$CONSOLE_AUTH_ENABLED" -eq 1 ]]; then
    local auth_summary
    if ! auth_summary="$(fdai_verify_easy_auth_boundary "$fqdn" "$CONSOLE_INGRESS_IP_RESTRICTED" "${FDAI_LIVE_PROBE_ATTEMPTS:-12}" "${FDAI_LIVE_PROBE_INTERVAL:-5}")"; then
      return 1
    fi
    if [[ "$auth_summary" == "ip_restricted_403" ]]; then
      echo "[update-console-azure] Console ingress returned 403 (IP-restricted ingress rules configured: ${CONSOLE_ALLOWED_IP_CIDRS:-<configured>}); accepting ARM readback."
      return 0
    fi
    echo "[update-console-azure] Console live health & fail-closed Easy Auth verified (${auth_summary})."
    return 0
  fi
  local attempt qh qr
  for attempt in $(seq 1 "${FDAI_LIVE_PROBE_ATTEMPTS:-12}"); do
    qh="$(curl --proto '=https' --tlsv1.2 -sS -m 8 -o /dev/null -w '%{http_code}' "https://${fqdn}/healthz" 2>/dev/null || echo 000)"
    qr="$(curl --proto '=https' --tlsv1.2 -sS -m 8 -o /dev/null -w '%{http_code}' "https://${fqdn}/readyz" 2>/dev/null || echo 000)"
    if [[ "$qh" == "200" && "$qr" == "200" ]]; then
      echo "[update-console-azure] Console live health verified (/healthz=200, /readyz=200)."
      return 0
    fi
    if [[ "$qh" == "403" && "${CONSOLE_INGRESS_IP_RESTRICTED:-0}" -eq 1 ]]; then
      echo "[update-console-azure] Console ingress returned 403 (IP-restricted ingress rules configured); accepting ARM readback."
      return 0
    fi
    sleep "${FDAI_LIVE_PROBE_INTERVAL:-5}"
  done
  echo "ERROR: Console live health check failed after rollout (https://${fqdn}: /healthz=${qh}, /readyz=${qr})." >&2
  return 1
}

# probe_k8s_forwarded_health <service> <port> <path>...: asks a pod of the service through the kubelet.
# The network policies of an installation admit only FDAI pods to Core and the Operator, so the
# API-server proxy times out there although the service is healthy. A forwarded port is not subject to them.
probe_k8s_forwarded_health() {
  local svc="$1" port="$2"; shift 2
  local log pid local_port="" path rc=0
  log="$(mktemp "${TMPDIR:-/tmp}/.fdai-update-forward-XXXXXX")"
  timeout 40 kubectl -n "$K8S_NAMESPACE" port-forward --address 127.0.0.1 "svc/${svc}" ":${port}" >"$log" 2>&1 &
  pid=$!
  for _ in $(seq 1 30); do
    local_port="$(sed -nE 's/^Forwarding from 127\.0\.0\.1:([0-9]+) .*/\1/p' "$log" | head -n 1)"
    [[ -n "$local_port" ]] && break
    kill -0 "$pid" 2>/dev/null || break
    sleep 0.5
  done
  if [[ -n "$local_port" ]]; then
    for path in "$@"; do
      curl --noproxy '*' -fsS -m 8 -o /dev/null "http://127.0.0.1:${local_port}${path}" 2>>"$log" || rc=1
    done
  else
    rc=1
  fi
  kill "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  [[ "$rc" -eq 0 ]] || K8S_PROBE_ERROR="$(grep -vE '^(Forwarding from|Handling connection)' "$log" | tail -n 1 | cut -c1-300 || true)"
  rm -f "$log"
  return "$rc"
}

probe_k8s_service_health() {
  # probe_k8s_service_health <service> <path>... via the API-server service proxy, then a forwarded port (no public exposure)
  local svc="$1"; shift
  local port path attempt ok K8S_PROBE_ERROR=""
  port="$(kubectl -n "$K8S_NAMESPACE" get svc "$svc" -o jsonpath='{.spec.ports[0].port}' 2>/dev/null || true)"
  [[ "$port" =~ ^[0-9]+$ ]] || { echo "[update-console-azure] NOTE: service '${svc}' not found; relying on rollout readback for it."; return 0; }
  for attempt in $(seq 1 "${FDAI_LIVE_PROBE_ATTEMPTS:-12}"); do
    ok=1
    for path in "$@"; do
      kubectl -n "$K8S_NAMESPACE" get --raw "/api/v1/namespaces/${K8S_NAMESPACE}/services/${svc}:${port}/proxy${path}" --request-timeout=10s >/dev/null 2>&1 || { ok=0; break; }
    done
    if [[ "$ok" -eq 0 ]] && probe_k8s_forwarded_health "$svc" "$port" "$@"; then
      ok=1
    fi
    if [[ "$ok" -eq 1 ]]; then
      echo "[update-console-azure] Live health verified for service ${svc} ($*)."
      return 0
    fi
    sleep "${FDAI_LIVE_PROBE_INTERVAL:-5}"
  done
  echo "ERROR: live health check failed for AKS service '${svc}' ($*).${K8S_PROBE_ERROR:+ Last answer: ${K8S_PROBE_ERROR}}" >&2
  return 1
}

verify_live_health() {
  [[ "$VERIFY_LIVE" -eq 1 ]] || return 0
  echo "[update-console-azure] Verifying live console readiness after rollout..."
  if [[ "$RUNTIME" == "aca" ]]; then
    # The console proxies to operator/core, so its /readyz covers core/operator-only updates too.
    if [[ -z "$CONSOLE_FQDN" ]]; then
      echo "[update-console-azure] NOTE: console ingress FQDN unknown; ARM readback (revision + traffic) verified only."
      return 0
    fi
    if [[ "${CONSOLE_INGRESS_EXTERNAL,,}" == "false" || "${ACA_ENV_INTERNAL,,}" == "true" ]]; then
      echo "[update-console-azure] Full-private ACA (internal environment/ingress) ARM readiness verified; skipping external HTTPS probe."
      return 0
    fi
    probe_https_health "$CONSOLE_FQDN"
  else
    local svc rc=0
    for comp in "${ALL_COMPONENTS[@]}"; do
      [[ -n "${APP_NAMES[$comp]:-}" ]] || continue
      svc="${APP_NAMES[$comp]}"
      if [[ "$comp" == "console-v1" ]]; then
        probe_k8s_service_health "$svc" /healthz /readyz || rc=1
      else
        probe_k8s_service_health "$svc" /healthz || rc=1
      fi
    done
    return "$rc"
  fi
}

# set_app_env <component> <app> <image> <KEY=VALUE...>: applies and verifies env values of one app.
set_app_env() {
  local comp="$1" app="$2" img="$3"
  shift 3
  if [[ "$RUNTIME" == "aca" ]]; then
    local c="${APP_CONTAINER_NAMES[$comp]:-}" c_args=()
    [[ -n "$c" ]] && c_args=(--container-name "$c")
    az_retry containerapp update -g "$RG" -n "$app" "${c_args[@]}" --set-env-vars "$@" -o none >/dev/null || return 1
    verify_workload_readback app "$app" "$img" "$comp"
  else
    kubectl -n "$K8S_NAMESPACE" set env "deployment/${app}" "$@" >/dev/null || return 1
    verify_workload_readback deploy "$app" "$img" "$comp"
  fi
}
set_core_env() { set_app_env core-control-plane "$@"; }

# Creates missing reader identities, grants read-only access and connects both to Core. Missing
# permission never fails the update: Core keeps observing what it can read, and the log says what to
# grant. Only Core's settings are restored when the new ones do not start.
apply_observer_access_if_needed() {
  [[ "$OBSERVER_ACCESS_PENDING" -eq 1 ]] || return 0
  local core="${APP_NAMES[core-control-plane]}" img="" i kv old=() missing
  echo "[update-console-azure] Updating observer access for all subscriptions..."
  if ! fdai_oa_apply; then
    echo "[update-console-azure] WARNING: observer access could not be read again; nothing was changed. Re-run the update to retry." >&2
    return 0
  fi
  missing="$(observer_core_missing)"
  [[ -n "$missing" ]] || return 0
  if [[ "$RUNTIME" == "aca" && "$missing" == *"identity "* ]]; then
    if ! az_retry containerapp identity assign -g "$RG" -n "$core" --user-assigned "${OA_POOL_IDS[@]}" -o none >/dev/null; then
      echo "[update-console-azure] WARNING: reader identities could not be attached to '${core}'; its settings are unchanged. Re-run the update to retry." >&2
      return 0
    fi
  elif [[ "$RUNTIME" == "aks" && "${#OA_POOL_NAMES[@]}" -gt 0 ]]; then
    local issuer
    issuer="$(az aks show -g "$RG" -n "$AKS_CLUSTER" --query oidcIssuerProfile.issuerUrl -o tsv 2>/dev/null || true)"
    if [[ -z "$issuer" ]] || ! fdai_oa_federate_pool "$issuer" "system:serviceaccount:${K8S_NAMESPACE}:fdai-core-sa" "aks-${K8S_NAMESPACE}-core"; then
      echo "[update-console-azure] WARNING: reader identities could not be linked to the Core service account; its settings are unchanged. Re-run the update to retry." >&2
      return 0
    fi
  fi
  for i in "${!T_COMP[@]}"; do
    [[ "${T_COMP[$i]}" == "core-control-plane" && "${T_NAME[$i]}" == "$core" ]] && img="${T_TGT_IMG[$i]}"
  done
  # An empty value reads as "not set" in Core, so restoring never needs a separate removal.
  for kv in "${OA_CORE_ENV[@]}"; do old+=("${kv%%=*}=$(observer_core_env "${kv%%=*}")"); done
  if set_core_env "$core" "$img" "${OA_CORE_ENV[@]}"; then
    echo "[update-console-azure] Verified observer access settings on ${core}."
    return 0
  fi
  echo "[update-console-azure] WARNING: Core did not become ready with the new observer settings; restoring the previous ones." >&2
  set_core_env "$core" "$img" "${old[@]}"
}

# Turns on scheduled mandatory monitoring, only after --enable-mandatory-monitoring.
apply_mandatory_monitoring_if_needed() {
  [[ "$MONITORING_PENDING" -eq 1 ]] || return 0
  local core="${APP_NAMES[core-control-plane]}" img="${CURRENT_IMAGES[core-control-plane]:-}" i old_enabled=true old_scheduler=false
  for i in "${!T_COMP[@]}"; do
    [[ "${T_COMP[$i]}" == "core-control-plane" && "${T_NAME[$i]}" == "$core" ]] && img="${T_TGT_IMG[$i]}"
  done
  # Core reads an empty value as off, so restoring writes the value that was in effect, not an empty one.
  [[ "$(monitoring_env_state FDAI_MANDATORY_MONITORING_ENABLED)" != "off" ]] || old_enabled=false
  [[ "$(monitoring_env_state FDAI_MANDATORY_SCHEDULER_ENABLED)" != "on" ]] || old_scheduler=true
  echo "[update-console-azure] Turning on mandatory monitoring on ${core}..."
  if set_core_env "$core" "$img" FDAI_MANDATORY_MONITORING_ENABLED=true FDAI_MANDATORY_SCHEDULER_ENABLED=true; then
    echo "[update-console-azure] Verified: ${core} is ready with mandatory monitoring turned on."
    return 0
  fi
  MONITORING_WARNING="mandatory monitoring was NOT turned on: Core did not become ready with it, so the previous setting was restored."
  print_monitoring_warning
  set_core_env "$core" "$img" "FDAI_MANDATORY_MONITORING_ENABLED=${old_enabled}" "FDAI_MANDATORY_SCHEDULER_ENABLED=${old_scheduler}"
}

# open_console_paths <console app> <error file> <path...> - returns 1 with the reason in the error file.
open_console_paths() {
  local console="$1" err="$2" revision
  fdai_easy_auth_allow_path "${ARM}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/${console}/authConfigs/current?api-version=2025-01-01" "${@:3}" 2>"$err" || return 1
  revision="$(az containerapp show -g "$RG" -n "$console" --query properties.latestReadyRevisionName -o tsv 2>/dev/null || true)"
  [[ -z "$revision" ]] || az containerapp revision restart -g "$RG" -n "$console" --revision "$revision" -o none 2>/dev/null || true
  echo "[update-console-azure] Verified: the sign-in settings of ${console} now let ${*:3} through; nothing else changed."
}

apply_icon_paths_if_needed() {
  [[ "$ICON_PATHS_PENDING" -eq 1 ]] || return 0
  local err
  err="$(mktemp)"
  TEMP_FILES+=("$err")
  open_console_paths "${APP_NAMES[console-v1]}" "$err" "${FDAI_CONSOLE_OPEN_PATHS[@]}" \
    || echo "[update-console-azure] WARNING: a browser may show the Microsoft icon instead of the FDAI icon, and the chat cannot open inside Teams ($(head -n 1 "$err")). The next update tries again." >&2
}

# Prepares the Microsoft 365 mail app and records its ID on the Console. A missing right never fails the
# update; only a Console that does not start with the new value and cannot be restored does.
apply_mail_app_if_needed() {
  [[ "$MAIL_APP_PENDING" -eq 1 ]] || return 0
  local console="${APP_NAMES[console-v1]}" img="${CURRENT_IMAGES[console-v1]:-}" i err
  err="$(mktemp)"
  TEMP_FILES+=("$err")
  echo "[update-console-azure] Preparing the Microsoft 365 mail app..."
  if ! fdai_mail_app_apply 2>"$err"; then
    echo "[update-console-azure] WARNING: the Microsoft 365 mail app is not complete ($(head -n 1 "$err")). Run the update again with an account that may register applications, or follow the commands on the Console mail card." >&2
  fi
  [[ "$MAIL_APP_OPEN_RETURN" -eq 0 ]] || open_console_paths "$console" "$err" "$FDAI_MAIL_APPROVAL_PATH" \
    || echo "[update-console-azure] WARNING: the mail approval still needs a browser that is signed in to the Console ($(head -n 1 "$err"))" >&2
  [[ -n "$MAIL_APP_ID" && "${MAIL_APP_RECORDED,,}" != "${MAIL_APP_ID,,}" ]] || return 0
  for i in "${!T_COMP[@]}"; do
    [[ "${T_COMP[$i]}" == "console-v1" && "${T_NAME[$i]}" == "$console" ]] && img="${T_TGT_IMG[$i]}"
  done
  if set_app_env console-v1 "$console" "$img" "FDAI_GRAPH_MAIL_APP_ID=${MAIL_APP_ID}"; then
    echo "[update-console-azure] Verified: ${console} knows the Microsoft 365 mail app ${MAIL_APP_ID}."
    return 0
  fi
  echo "[update-console-azure] WARNING: the Console did not become ready with the mail app ID; restoring the previous value." >&2
  set_app_env console-v1 "$console" "$img" "FDAI_GRAPH_MAIL_APP_ID=${MAIL_APP_RECORDED}"
}

# Prepares the mail Logic App and tells the Console and Core its address. A missing right never fails the
# update; only an app that does not start with the new value and cannot be restored does.
apply_mail_logic_app_if_needed() {
  [[ "$MAIL_LOGIC_PENDING" -eq 1 ]] || return 0
  local err comp app img i kv new old
  err="$(mktemp)"
  TEMP_FILES+=("$err")
  echo "[update-console-azure] Preparing the mail Logic App..."
  if ! fdai_mail_logic_apply 2>"$err"; then
    echo "[update-console-azure] WARNING: the mail Logic App is not complete ($(head -n 1 "$err")). Run the update again with an account that is Owner of '${RG}'." >&2
  fi
  [[ -n "$MAIL_LOGIC_URL" && -n "$MAIL_LOGIC_CONNECTION_ID" ]] || return 0
  for comp in core-control-plane console-v1; do
    [[ "$comp" != "core-control-plane" ]] || mail_logic_core_selected || continue
    new=("FDAI_MAIL_LOGIC_APP_URL=${MAIL_LOGIC_URL}") old=()
    [[ "$comp" != "console-v1" ]] || new+=("FDAI_MAIL_CONNECTION_ID=${MAIL_LOGIC_CONNECTION_ID}")
    for kv in "${new[@]}"; do old+=("${kv%%=*}=${MAIL_LOGIC_RECORDED[$comp ${kv%%=*}]:-}"); done
    [[ "${new[*]}" != "${old[*]}" ]] || continue
    app="${APP_NAMES[$comp]}" img="${CURRENT_IMAGES[$comp]:-}"
    for i in "${!T_COMP[@]}"; do
      [[ "${T_COMP[$i]}" == "$comp" && "${T_NAME[$i]}" == "$app" ]] && img="${T_TGT_IMG[$i]}"
    done
    if set_app_env "$comp" "$app" "$img" "${new[@]}"; then
      echo "[update-console-azure] Verified: ${app} knows the mail Logic App."
      continue
    fi
    echo "[update-console-azure] WARNING: ${app} did not become ready with the mail Logic App settings; restoring the previous values." >&2
    set_app_env "$comp" "$app" "$img" "${old[@]}" || return 1
  done
}

# Grants one app the role to call the model. Returns 1 when Azure refused.
grant_ai_model_role() {
  local comp="$1" principal err
  principal="$(jq -r '.principal_id' <<<"${AI_APPS[$comp]}")"
  if [[ -z "$principal" ]]; then
    OPENAI_WARNINGS+=("${comp}: could not determine which managed identity it uses, so access to ${OAI_NAME} was not granted.")
    return 0
  fi
  err="$(fdai_ensure_openai_role "$principal" "$OAI_ID" 2>&1)" && return 0
  AI_MODEL_GRANTS+=("${comp}: could not grant '${FDAI_OPENAI_ROLE}' on ${OAI_NAME} (${err#ERROR: }). AI features fail until an Azure RBAC admin runs: $(fdai_openai_grant_command "$principal" "$OAI_ID")")
  return 1
}

grant_ai_model_roles() {
  local comp refused=0
  AI_MODEL_GRANTS=()
  for comp in "${AI_MODEL_TARGETS[@]}"; do grant_ai_model_role "$comp" || refused=1; done
  return "$refused"
}

# Connects or creates the AI model that the plan names, then tells the apps. Nothing about the model fails the
# update; only an app that does not start with the new settings and cannot be restored does.
apply_ai_model_if_needed() {
  [[ "$AI_MODEL_PENDING" -eq 1 ]] || return 0
  local comp app img i kv cfg new=() old=() source_cfg account pe_log ok=1 AI_MODEL_GRANTS=() console_principal
  local FDAI_AZ_DEADLINE=$((SECONDS + FDAI_AI_MODEL_CREATE_SECS))
  echo "[update-console-azure] Preparing the AI model..."
  if [[ "$AI_MODEL_PLAN" == "share" ]]; then
    source_cfg="${AI_APPS[$AI_MODEL_SOURCE]}"
    account="${AI_ACCOUNTS[$AI_MODEL_SOURCE]}"
    OAI_ENDPOINT="$(jq -r '.endpoint' <<<"$source_cfg")" OAI_DEPLOYMENT="$(jq -r '.deployment' <<<"$source_cfg")"
    OAI_API_VERSION="$(jq -r 'if .api_version == "" then "2024-10-21" else .api_version end' <<<"$source_cfg")"
    OAI_ID="$account" OAI_NAME="${account##*/}" OAI_RG="$(cut -d/ -f5 <<<"$account")"
    grant_ai_model_roles || true
  else
    OAI_ENDPOINT="" OAI_DEPLOYMENT="" OAI_ID=""
    PE_AI_NAME="pep-${AI_ACCOUNT_NAME}-ai"
    openai_unbound "" ""
    discover_openai_account
    if [[ -n "$OAI_ENDPOINT" ]] && ! grant_ai_model_roles && [[ "$AI_MODEL_MODE" == "auto" ]] && ! openai_account_is_ours; then
      # The caller may be allowed to grant roles on an account in the group of this installation.
      openai_unbound permission "this run may not grant access to the account ${OAI_RG}/${OAI_NAME}"
      OAI_ENDPOINT="" OAI_DEPLOYMENT="" OAI_ID=""
      create_openai_account
      [[ -z "$OAI_ENDPOINT" ]] || grant_ai_model_roles || true
    fi
    if [[ -z "$OAI_ENDPOINT" || -z "$OAI_DEPLOYMENT" ]]; then
      ai_model_missing
      echo "[update-console-azure] WARNING: ${AI_MODEL_WARNING}" >&2
      return 0
    fi
    if openai_account_is_ours; then
      if [[ "$NETWORK_MODE" != "public" ]] && ! verify_private_endpoint_and_dns "$(openai_private_dns_zone)" account "$OAI_ID" "$PE_AI_NAME" "$OAI_VNET"; then
        pe_log="$(mktemp)"
        TEMP_FILES+=("$pe_log")
        # The helper ends its shell on an error, so it runs in one of its own.
        if ! (trap - EXIT INT TERM; ensure_private_endpoint_and_dns "$(openai_private_dns_zone)" account "$OAI_ID" "$PE_AI_NAME" "psc-${AI_ACCOUNT_NAME}-ai" "link-${OAI_VNET}-ai" "$OAI_VNET" "$OAI_PE_SUBNET") 2>"$pe_log" \
          || ! verify_private_endpoint_and_dns "$(openai_private_dns_zone)" account "$OAI_ID" "$PE_AI_NAME" "$OAI_VNET"; then
          sed 's/^/  /' "$pe_log" >&2
          openai_unbound network "the model exists, but the private endpoint '${PE_AI_NAME}' could not be set up ($(first_error_line "$(<"$pe_log")" | grep . || echo "${STAGE_DRIFT_REASON:-unknown}"))"
          ai_model_missing
          echo "[update-console-azure] WARNING: ${AI_MODEL_WARNING}" >&2
          return 0
        fi
      fi
      console_principal="$(jq -r '.principal_id // empty' <<<"${AI_APPS[console-v1]:-null}")"
      [[ -z "$console_principal" ]] || openai_allow_console_models "$console_principal" "$OAI_ID" \
        || echo "[update-console-azure] NOTE: the Console cannot create more AI models in '${OAI_NAME}' until an Azure RBAC Admin grants ${console_principal} the role '${FDAI_OPENAI_MANAGER_ROLE}' on ${OAI_ID}. AI chat works without it." >&2
    fi
  fi
  OPENAI_WARNINGS+=("${AI_MODEL_GRANTS[@]}")

  FDAI_AZ_DEADLINE="" # the apps below must get their settings, or their earlier ones back
  new=("AZURE_OPENAI_ENDPOINT=${OAI_ENDPOINT}" "FDAI_LLM_ENDPOINT=${OAI_ENDPOINT}" "AZURE_OPENAI_DEPLOYMENT_NAME=${OAI_DEPLOYMENT}"
    "AZURE_OPENAI_API_VERSION=${OAI_API_VERSION}" "LLM_MODE=azure" "FDAI_NARRATOR_AUTO_SELECT=0")
  for comp in "${AI_MODEL_TARGETS[@]}"; do
    app="${APP_NAMES[$comp]}" img="${CURRENT_IMAGES[$comp]:-}" old=()
    for i in "${!T_COMP[@]}"; do
      [[ "${T_COMP[$i]}" == "$comp" && "${T_NAME[$i]}" == "$app" ]] && img="${T_TGT_IMG[$i]}"
    done
    cfg="$(app_env_json "$comp" || true)"
    for kv in "${new[@]}"; do old+=("${kv%%=*}=$(jq -r --arg k "${kv%%=*}" '[.[] | select(.name == $k) | .value][0] // empty' <<<"${cfg:-[]}")"); done
    if set_app_env "$comp" "$app" "$img" "${new[@]}"; then
      echo "[update-console-azure] Verified: ${app} has the settings of the AI model '${OAI_DEPLOYMENT}' in ${OAI_NAME}."
      continue
    fi
    ok=0
    OPENAI_WARNINGS+=("${comp}: it did not become ready with the AI model settings, so its earlier settings were restored.")
    echo "[update-console-azure] WARNING: Azure OpenAI: ${OPENAI_WARNINGS[-1]}" >&2
    set_app_env "$comp" "$app" "$img" "${old[@]}" || return 1
  done
  [[ "$ok" -eq 0 ]] || echo "[update-console-azure] AI model connected in the settings: ${OAI_DEPLOYMENT} in ${OAI_RG}/${OAI_NAME}. Whether the apps can reach it over the network was not tested: ask a question in the AI chat. A new role can take a few minutes to apply."
}

# The Core image carries the AKS observer. The Console offers it for new observers, so it learns the new address.
_core_image_env=()
for _i in "${!T_COMP[@]}"; do
  [[ "${T_COMP[$_i]}" == "core-control-plane" && "${T_NAME[$_i]}" == "${APP_NAMES[core-control-plane]:-}" \
    && "${T_TGT_IMG[$_i]}" == *@sha256:* ]] && _core_image_env=("FDAI_CORE_IMAGE=${T_TGT_IMG[$_i]}")
done

# The installer tells each Container App which database it uses, without a credential, so that the system
# map can show it. The map reads this setting from Azure, which has no such record for apps on AKS.
_db_host_env=()
if [[ "$RUNTIME" == "aca" && "$ALL_ALREADY_CURRENT" -eq 0 ]]; then
  _db_host="$(database_host_of "$(read_db_url 2>/dev/null || true)")"
  [[ -z "$_db_host" ]] || _db_host_env=("FDAI_DATABASE_HOST=${_db_host}")
fi

# On AKS, the Console learns which secrets each identity reads, so that it can compare the rights secret by secret.
_vault_reads_env=()
[[ "$RUNTIME" == "aca" ]] || mapfile -t _vault_reads_env < <(fdai_kv_aks_reads_env "$K8S_NAMESPACE")

# An older version did not note who installed FDAI and which accounts belong to it. With the note, Core can prove
# from the Activity Log which old role alerts come from the installation.
_install_accounts_env=()
note_installation_accounts() {
  local settings accounts core="" pair comp principal at parts=() maintainers=()
  # The agent is found by its image, together with the other workloads.
  for at in "${!T_COMP[@]}"; do
    [[ "${T_COMP[$at]}" != lifecycle-agent ]] || APP_NAMES[lifecycle-agent]="${T_NAME[$at]}"
  done
  settings="$(app_env_json core-control-plane)" || return 0
  accounts="$(jq -r '"accounts=" + ([.[] | select(.name == "FDAI_INSTALLATION_ACCOUNTS") | .value // ""][0] // "")' <<<"${settings:-[]}" 2>/dev/null)" || return 0
  [[ "$accounts" == accounts=* ]] || return 0
  accounts="${accounts#accounts=}"
  if [[ -n "$accounts" ]]; then
    # An agent that came after the note is added to it. Nothing else in the note changes.
    [[ "${accounts,,}" != *agent=* ]] || return 0
    principal="$(app_identity_principal lifecycle-agent | sed -n 's/^principal=//p')" || principal=""
    [[ "$principal" =~ ^[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}$ && "${accounts,,}" != *"${principal,,}"* ]] || return 0
    _install_accounts_env=("FDAI_INSTALLATION_ACCOUNTS=${accounts},agent=${principal,,}")
    return 0
  fi
  for pair in core:core-control-plane console:console-v1 operator:operator-service agent:lifecycle-agent; do
    comp="${pair#*:}"
    principal="$(app_identity_principal "$comp" | sed -n 's/^principal=//p')" || principal=""
    [[ -z "$principal" ]] || parts+=("${pair%%:*}=${principal}")
    [[ "${pair%%:*}" != core ]] || core="$principal"
  done
  [[ -n "$core" ]] || return 0
  if [[ "$RUNTIME" == "aks" ]]; then
    parts+=("kubelet=$(az aks show -g "$RG" -n "${AKS_CLUSTER:-}" --query identityProfile.kubeletidentity.objectId -o tsv 2>/dev/null </dev/null || true)")
  fi
  mapfile -t maintainers < <(jq -r '.[] | select(.name == "FDAI_MAINTAINERS") | .value // ""' <<<"$settings" 2>/dev/null | tr ', ' '\n\n' | grep .)
  mapfile -t _install_accounts_env < <(fdai_installation_accounts "$(fdai_installer_of "$core" "$SUB_ID" "${maintainers[@]}" "$(fdai_signed_in_oid "$SUB_ID")")" "${parts[@]}")
}
[[ "$ALL_ALREADY_CURRENT" -eq 1 ]] || note_installation_accounts

update_stage rollout
fdai_installation_status_again update-console-azure "$HUB_URL" "${STATUS_SOURCE[@]}"
[[ "$ALL_ALREADY_CURRENT" -eq 1 ]] || ROLLOUT_BEGAN="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
for _i in "${!T_COMP[@]}"; do
  comp="${T_COMP[$_i]}"
  app="${T_NAME[$_i]}"
  tgt_img="${T_TGT_IMG[$_i]}"
  _new_env=()
  [[ "$comp" != "console-v1" ]] || _new_env=("${_core_image_env[@]}" "${_vault_reads_env[@]}")
  case "$comp" in core-control-plane | operator-service | console-v1) _new_env+=("${_db_host_env[@]}") ;; esac
  [[ "$comp" != "core-control-plane" ]] || _new_env+=("${_install_accounts_env[@]}")
  if [[ "${T_CUR_IMG[$_i]}" == "$tgt_img" ]]; then
    echo "[update-console-azure] Verified ${comp} (${app}) on ${tgt_img} (already current)."
    continue
  fi
  echo "[update-console-azure] Rolling out ${comp} (${app}) -> ${tgt_img}..."
  # Record the workload BEFORE mutation so a failed/partial update is also rolled back.
  UPDATED_IDX+=("$_i")
  _set_err="$(mktemp "${TMPDIR:-/tmp}/.fdai-set-err-XXXXXX")"
  TEMP_FILES+=("$_set_err")
  if ! FDAI_AZ_ERR_FILE="$_set_err" set_workload_image "${T_KIND[$_i]}" "$app" "${T_CONTAINER[$_i]}" "$tgt_img" "${_new_env[@]}"; then
    print_refused_pull "$(<"$_set_err")"
    # The Azure CLI writes a progress bar with carriage returns to the same stream.
    tr '\r' '\n' < "$_set_err" | grep -oE '(ERROR|Error|Bad Request).*' | tail -n 5 | cut -c1-900 >&2 || true
    echo "ERROR: failed to update ${T_KIND[$_i]} '${app}'." >&2
    rollback_updated_components
    exit 1
  fi
  if ! verify_workload_readback "${T_KIND[$_i]}" "$app" "$tgt_img" "$comp"; then
    echo "ERROR: independent readback verification failed for ${comp} (${app})." >&2
    rollback_updated_components
    exit 1
  fi
  echo "[update-console-azure] Verified ${comp} (${app}) on ${tgt_img}."
done

update_stage settings
if ! repair_aca_auth_if_needed; then
  rollback_updated_components
  exit 1
fi

if ! apply_observer_access_if_needed; then
  rollback_updated_components
  exit 1
fi

if ! apply_mandatory_monitoring_if_needed; then
  rollback_updated_components
  exit 1
fi

apply_icon_paths_if_needed
if ! apply_mail_app_if_needed; then
  rollback_updated_components
  exit 1
fi

if ! apply_mail_logic_app_if_needed; then
  rollback_updated_components
  exit 1
fi

if ! apply_ai_model_if_needed; then
  rollback_updated_components
  exit 1
fi

if ! apply_edition_if_needed; then
  rollback_updated_components
  exit 1
fi

update_stage verify
if ! verify_live_health; then
  restore_edition || true
  rollback_updated_components
  exit 1
fi
record_baseline
print_final_state
update_stage ""

echo ""
print_monitoring_warning
print_edition_warning
print_access_warnings
print_key_vault_note
snapshot_set finished_at "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
echo "[update-console-azure] READY: updated ${RG} (${RUNTIME^^}) -> release ${RESOLVED_VERSION} (${IMPORT_COMPONENTS[*]})."
if [[ -n "$CONSOLE_FQDN" ]]; then
  echo "[update-console-azure] Console URL: https://${CONSOLE_FQDN}"
fi
echo "[update-console-azure] Rollback snapshot: ${SNAPSHOT_FILE}"
report_installation
