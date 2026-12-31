# shellcheck shell=bash disable=SC2034,SC2154
# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1
# Going back to the stored data from before an update. Sourced by update-console-azure.sh, which goes back with the
# apps first. lib/database-return-point.sh holds the part that runs next to the database.
#
# A database inside the installation goes back to the file that the update left on its volume. For a server of
# Azure Database for PostgreSQL, Azure restores its own backup into a second server. That server exists only for the
# copy: it gets a private endpoint next to the one of the used server, and both are deleted afterwards. In both cases
# the used server and its address stay, so no app needs another setting.

RETURN_DATA=0 RETURN_UNDO=0
RETURN_AT="" RETURN_EXPECT="" RETURN_RESULT=""
RETURN_SOURCE_HOST="" RETURN_SOURCE_SERVER="" RETURN_SOURCE_ENDPOINT="" RETURN_SOURCE_SECRET="fdai-return-source"
RETURN_CLEANUP=0

# snapshot_note <file> <key> <value>
snapshot_note() {
  (umask 077; jq --arg k "$2" --arg v "$3" '.[$k] = $v' "$1" > "$1.tmp") && mv "$1.tmp" "$1"
  chmod 600 "$1"
}

# snapshot_database_job: what a later return needs to start the database job, which looks nothing up again.
snapshot_database_job() {
  snapshot_set migrator_image "$MIGRATOR_IMAGE_REF"
  snapshot_set aca_environment "${ACA_ENV_ID:-}"
  snapshot_set aca_region "${ACA_REGION:-}"
  snapshot_set aca_identity "${ACA_UAMI_MIGRATE:-}"
  snapshot_set registry "${TARGET_ACR_LOGIN:-}"
  snapshot_set direct_pull "${USE_DIRECT_PULL:-0}"
}

# snapshot_return_point: the return point that the finished database job reported.
snapshot_return_point() {
  [[ -n "${DB_RESULT:-}" ]] || return 0
  snapshot_set return_point_at "$(jq -r '.backup_at // empty' <<<"$DB_RESULT")"
  snapshot_set records "$(jq -c '.records.before // empty' <<<"$DB_RESULT")"
  echo "FDAI_RETURN_POINT_JSON=$(jq -c --arg s "$SNAPSHOT_FILE" --slurpfile snap "$SNAPSHOT_FILE" '
    {snapshot: ($s | split("/") | last), at: (.backup_at // (if .managed then $snap[0].pitr_restore_point else null end)), mb: (.backup_file_mb // null), managed, records}' <<<"$DB_RESULT")"
}

return_explain() {
  case "$1" in
    no_return_point) echo "the update left no copy of the database that can be read." ;;
    other_point) echo "a later update has replaced the copy from before this update." ;;
    no_room) echo "the volume of the database has too little free space for a second copy. Enlarge the volume, then start again." ;;
    unreadable) echo "the copy could not be read in full." ;;
    in_use) echo "programs kept using the database, so it could not be exchanged. Start again at a quieter time." ;;
    unreachable) echo "the database did not answer. Check that its server is running." ;;
    nothing_kept) echo "the database from before the return is no longer kept." ;;
    *) echo "the database job ended without a result." ;;
  esac
}

# finish_return_job <mode> <1 when the job succeeded> <delete command...>: sets RETURN_RESULT or ends the script.
finish_return_job() {
  local mode="$1" ok="$2" line
  shift 2
  line="$(sed -n 's/^.*FDAI_RETURN_JSON=//p' <<<"$DB_LOG" | tail -n 1)"
  jq -e '.result | type == "string"' <<<"${line:-null}" >/dev/null 2>&1 || line=""
  # The job can end before its own part starts, for example because somebody stopped the used database meanwhile.
  if [[ -z "$line" ]]; then
    line="$(sed -n 's/^.*FDAI_DATABASE_JSON=//p' <<<"$DB_LOG" | tail -n 1 | jq -c --arg m "$mode" '
      select(.result == "blocked" and .reason == "unreachable") | {mode: $m, result: "blocked", reason: (if $m == "restore-drill" then "used_unreachable" else .reason end)}' 2>/dev/null)" || line=""
  fi
  # The job holds the address of the restored server, so it does not stay.
  "$@" >/dev/null 2>&1 || true
  if [[ -z "$line" && "$ok" -eq 1 && "$mode" != return-check && "$mode" != restore-drill ]]; then
    line="$(jq -cn --arg m "$mode" '{mode: $m, result: "ok", reason: "no_log"}')"
  fi
  if [[ -n "$line" && "$(jq -r .result <<<"$line")" == ok ]]; then
    RETURN_RESULT="$line"
    return 0
  fi
  if [[ "$mode" == restore-drill ]]; then
    grep -vE 'FDAI_DATABASE_JSON=|FDAI_RETURN_JSON=' <<<"$DB_LOG" | tail -n 8 | cut -c1-400 >&2 || true
    drill_put '. + ($r // {} | {tables, rows, mb, missing, empty} | with_entries(select(.value != null)))' --argjson r "${line:-null}"
    drill_stop "$(jq -r '.reason // "no_result"' <<<"${line:-null}")"
  fi
  echo "FDAI_RETURN_JSON=${line:-$(jq -cn --arg m "$mode" '{mode: $m, result: "blocked", reason: "no_result"}')}"
  grep -vE 'FDAI_DATABASE_JSON=|FDAI_RETURN_JSON=' <<<"$DB_LOG" | tail -n 8 | cut -c1-400 >&2 || true
  echo "ERROR: The stored data was not taken back, because $(return_explain "$(jq -r '.reason // empty' <<<"${line:-null}")") FDAI uses its database as it was." >&2
  exit 3
}

# return_cleanup: deletes the restored server and its endpoint. Only names that this run made are deleted.
return_cleanup() {
  [[ "$RETURN_CLEANUP" -eq 1 && -n "$RETURN_SOURCE_SERVER" ]] || return 0
  RETURN_CLEANUP=0
  echo "[update-console-azure] Deleting the temporary database server '${RETURN_SOURCE_SERVER}'..."
  [[ "$RUNTIME" != "aks" ]] || kubectl -n "$K8S_NAMESPACE" delete secret "$RETURN_SOURCE_SECRET" --ignore-not-found >/dev/null 2>&1 || true
  [[ -z "$RETURN_SOURCE_ENDPOINT" ]] || az network private-endpoint delete -g "$RG" -n "$RETURN_SOURCE_ENDPOINT" -o none </dev/null >/dev/null 2>&1 || true
  if ! az postgres flexible-server delete -g "$RG" -n "$RETURN_SOURCE_SERVER" --yes -o none </dev/null >/dev/null 2>&1; then
    echo "WARNING: the temporary database server could not be deleted, and it costs money. Delete it with: az postgres flexible-server delete -g ${RG} -n ${RETURN_SOURCE_SERVER} --subscription ${SUB_ID}" >&2
  fi
}

# return_need_backup <server> <time>: before any app goes back, Azure must still have the backup.
return_need_backup() {
  az postgres flexible-server show -g "$RG" -n "$1" -o json </dev/null 2>/dev/null \
    | jq -e --arg at "$2" '(.backup.earliestRestoreDate // "9999") | .[0:19] <= $at[0:19]' >/dev/null 2>&1 && return 0
  echo "FDAI_RETURN_JSON=$(jq -cn '{mode: "return-check", result: "blocked", reason: "no_return_point"}')"
  echo "ERROR: Azure keeps no backup of '$1' from $2 any more, so only the apps can go back. Nothing was changed." >&2
  exit 3
}

# return_restore_server <server> <time>: Azure restores its backup of that time into a second server that the job can reach.
return_restore_server() {
  local server="$1" at="$2" info id err endpoint zones subnet zone i=0 args=()
  info="$(az postgres flexible-server show -g "$RG" -n "$server" -o json </dev/null)"
  # A restore drill has chosen its name already and deletes its server by itself.
  if [[ -z "$RESTORE_DRILL" ]]; then
    RETURN_SOURCE_SERVER="$(printf '%.48s' "$server")-back$(tr -dc '0-9' <<<"$at" | cut -c5-12)"
    RETURN_CLEANUP=1
  fi
  echo "[update-console-azure] Azure restores the backup of ${at} into the temporary server '${RETURN_SOURCE_SERVER}'. This can take 10 minutes to some hours, depending on the size. FDAI keeps running meanwhile."
  if ! az postgres flexible-server show -g "$RG" -n "$RETURN_SOURCE_SERVER" -o none </dev/null >/dev/null 2>&1; then
    if ! err="$(az postgres flexible-server restore -g "$RG" -n "$RETURN_SOURCE_SERVER" --source-server "$(jq -r .id <<<"$info")" --restore-time "$at" --yes -o none </dev/null 2>&1)"; then
      echo "ERROR: Azure could not restore the backup. The stored data was not changed. Azure said: ${err:0:600}" >&2
      exit 3
    fi
  fi
  [[ -z "$RESTORE_DRILL" ]] || drill_restored
  RETURN_SOURCE_HOST="$(az postgres flexible-server show -g "$RG" -n "$RETURN_SOURCE_SERVER" --query fullyQualifiedDomainName -o tsv </dev/null)"
  # A restored server has the login of the original, but not its endpoint and not its firewall rules.
  endpoint="$(az network private-endpoint list -g "$RG" -o json </dev/null 2>/dev/null | jq -c --arg id "$(jq -r .id <<<"$info")" '
    [.[] | select(any((.privateLinkServiceConnections + (.manualPrivateLinkServiceConnections // []))[]?; (.privateLinkServiceId | ascii_downcase) == ($id | ascii_downcase)))][0] // empty')" || endpoint=""
  id="$(az postgres flexible-server show -g "$RG" -n "$RETURN_SOURCE_SERVER" --query id -o tsv </dev/null)"
  if [[ -n "$endpoint" ]]; then
    subnet="$(jq -r .subnet.id <<<"$endpoint")"
    RETURN_SOURCE_ENDPOINT="pep-${RETURN_SOURCE_SERVER}"
    if ! err="$(az network private-endpoint create -g "$RG" -n "$RETURN_SOURCE_ENDPOINT" --subnet "$subnet" -l "$(jq -r .location <<<"$endpoint")" \
      --private-connection-resource-id "$id" --group-id postgresqlServer --connection-name "${RETURN_SOURCE_ENDPOINT}" -o none </dev/null 2>&1)"; then
      echo "ERROR: the temporary server could not get a private address. The stored data was not changed. Azure said: ${err:0:600}" >&2
      exit 3
    fi
    zones="$(az network private-endpoint dns-zone-group list -g "$RG" --endpoint-name "$(jq -r .name <<<"$endpoint")" --query "[].privateDnsZoneConfigs[].privateDnsZoneId" -o tsv </dev/null 2>/dev/null || true)"
    while IFS= read -r zone; do
      [[ -z "$zone" ]] || { args+=(--private-dns-zone "$zone"); i=$((i + 1)); }
    done <<<"$zones"
    if [[ "$i" -gt 0 ]]; then
      az network private-endpoint dns-zone-group create -g "$RG" --endpoint-name "$RETURN_SOURCE_ENDPOINT" -n default "${args[@]:0:2}" --zone-name postgresqlServer -o none </dev/null >/dev/null || {
        echo "ERROR: the temporary server could not get its name in the private DNS zone. The stored data was not changed." >&2
        exit 3
      }
    else
      # The names of this installation are kept elsewhere, and nobody would add this one. The address works as well,
      # because the connection is encrypted without comparing the name.
      RETURN_SOURCE_HOST="$(az network private-endpoint show -g "$RG" -n "$RETURN_SOURCE_ENDPOINT" --query 'customDnsConfigs[0].ipAddresses[0]' -o tsv </dev/null)"
    fi
  else
    az postgres flexible-server firewall-rule create -g "$RG" -s "$RETURN_SOURCE_SERVER" -n AllowAzureServices \
      --start-ip-address 0.0.0.0 --end-ip-address 0.0.0.0 -o none </dev/null >/dev/null 2>&1 || true
  fi
}

# load_return_settings <snapshot>: what the database job needs.
load_return_settings() {
  local snap="$1" i newer
  MIGRATOR_IMAGE_REF="$(jq -r '.migrator_image // empty' "$snap")"
  ACA_ENV_ID="$(jq -r '.aca_environment // empty' "$snap")"
  ACA_REGION="$(jq -r '.aca_region // empty' "$snap")"
  ACA_UAMI_MIGRATE="$(jq -r '.aca_identity // empty' "$snap")"
  TARGET_ACR_LOGIN="$(jq -r '.registry // empty' "$snap")"
  USE_DIRECT_PULL="$(jq -r '.direct_pull // "0"' "$snap")"
  RETURN_EXPECT="$(jq -r '.return_point_at // empty' "$snap")"
  RG_LOCATION="${RG_LOCATION:-$ACA_REGION}"
  declare -gA APP_NAMES
  for i in "${!T_COMP[@]}"; do
    [[ "${T_KIND[$i]}" != app || -n "${APP_NAMES[${T_COMP[$i]}]:-}" ]] || APP_NAMES["${T_COMP[$i]}"]="${T_NAME[$i]}"
  done
  if [[ -z "$MIGRATOR_IMAGE_REF" || ( "$RUNTIME" == aca && -z "$ACA_ENV_ID" ) ]]; then
    echo "ERROR: this update kept no copy of the stored data, so only the apps can go back." >&2
    exit 3
  fi
  newer="$(jq -r '.database_server // empty' "$snap")"
  if [[ "$newer" == *".${FDAI_PG_DNS_SUFFIX,,}" ]]; then
    [[ "$RETURN_UNDO" -eq 1 ]] || return_need_backup "${newer%%.*}" "$(jq -r .pitr_restore_point "$snap")"
    return 0
  fi
  # Only the last update has a return point on the volume of the database.
  for newer in "$(dirname "$snap")"/*.json; do
    [[ "$newer" -nt "$snap" && "$newer" != "$snap" ]] || continue
    if jq -e --arg rg "$RG" --arg at "$(jq -r .created_at "$snap")" '(.resource_group | ascii_downcase) == ($rg | ascii_downcase) and .created_at > $at and (.return_point_at // "") != ""' "$newer" >/dev/null 2>&1; then
      echo "FDAI_RETURN_JSON=$(jq -cn '{mode: "return-check", result: "blocked", reason: "other_point"}')"
      echo "ERROR: a later update of this installation exists, so the stored data can go back only to the time before that update." >&2
      exit 3
    fi
  done
}

# return_check <snapshot>: counts what would be missing. It changes nothing that FDAI uses.
return_check() {
  local snap="$1" host before
  host="$(jq -r '.database_server // empty' "$snap")"
  run_database_job return-check
  if [[ "$host" == *".${FDAI_PG_DNS_SUFFIX,,}" ]]; then
    # The counts from before the update tell the same without a restored server.
    before="$(jq -c '.records // "" | if type == "string" and . != "" then fromjson else {} end' "$snap" 2>/dev/null || echo '{}')"
    RETURN_RESULT="$(jq -c --argjson was "$before" --arg at "$(jq -r .pitr_restore_point "$snap")" '
      (. + {at: $at, managed: true, lost: ([(.rows // {}) | to_entries[] | select($was[.key] != null and .value > $was[.key]) | {key, value: (.value - $was[.key])}] | from_entries)})' <<<"$RETURN_RESULT")"
  fi
  echo "FDAI_RETURN_JSON=${RETURN_RESULT}"
  echo "[update-console-azure] The stored data can go back to $(jq -r '.at // "the time before the update"' <<<"$RETURN_RESULT"). $(jq -r '(.lost // {}) | to_entries | if length == 0 then "No record was added since then." else "\(map(.value) | add) records in \(length) tables were added since then and would be missing: \(sort_by(-.value) | .[0:8] | map("\(.key) \(.value)") | join(", "))" end' <<<"$RETURN_RESULT")"
}

# return_restart_apps: the apps drop what they remember of the replaced database.
return_restart_apps() {
  local i rev failed=()
  for i in "${!T_COMP[@]}"; do
    case "${T_KIND[$i]}" in
      app)
        rev="$(az containerapp show -g "$RG" -n "${T_NAME[$i]}" --query properties.latestReadyRevisionName -o tsv </dev/null 2>/dev/null || true)"
        [[ -n "$rev" ]] && az_retry containerapp revision restart -g "$RG" -n "${T_NAME[$i]}" --revision "$rev" -o none </dev/null >/dev/null || failed+=("${T_NAME[$i]}") ;;
      deploy)
        kubectl -n "$K8S_NAMESPACE" rollout restart "deployment/${T_NAME[$i]}" >/dev/null || failed+=("${T_NAME[$i]}") ;;
    esac
  done
  for i in "${!T_COMP[@]}"; do
    [[ "${T_KIND[$i]}" == app || "${T_KIND[$i]}" == deploy ]] || continue
    verify_workload_readback "${T_KIND[$i]}" "${T_NAME[$i]}" "$(running_image_of "$i")" "${T_COMP[$i]}" || failed+=("${T_NAME[$i]}")
  done
  [[ "${#failed[@]}" -eq 0 ]] || echo "WARNING: these apps did not restart as expected: ${failed[*]}. Their connection to the database comes back by itself. Restart them if a page stays empty." >&2
}

# After a return the older image runs. After an undo it is whatever runs now.
running_image_of() {
  if [[ "$RETURN_UNDO" -eq 0 ]]; then printf '%s' "${T_CUR_IMG[$1]}"; return 0; fi
  if [[ "${T_KIND[$1]}" == app ]]; then
    az containerapp show -g "$RG" -n "${T_NAME[$1]}" --query properties -o json </dev/null 2>/dev/null | jq -r '.template.containers[0].image // empty' || true
  else
    kubectl -n "$K8S_NAMESPACE" get "deployment/${T_NAME[$1]}" -o "jsonpath={.spec.template.spec.containers[0].image}" 2>/dev/null || true
  fi
}

# return_data <snapshot>: exchanges the databases. The apps have gone back already.
return_data() {
  local snap="$1" host
  host="$(jq -r '.database_server // empty' "$snap")"
  if [[ "$RETURN_UNDO" -eq 1 ]]; then
    run_database_job return-undo
  else
    if [[ "$host" == *".${FDAI_PG_DNS_SUFFIX,,}" ]]; then
      RETURN_AT="$(jq -r '.pitr_restore_point // empty' "$snap")"
      return_restore_server "${host%%.*}" "$RETURN_AT"
    fi
    run_database_job return
  fi
  return_cleanup
  echo "FDAI_RETURN_JSON=${RETURN_RESULT}"
  return_restart_apps
  if [[ "$RETURN_UNDO" -eq 1 ]]; then
    echo "[update-console-azure] Verified: FDAI uses the database from before the return again."
  else
    echo "[update-console-azure] Verified: the stored data is as it was at $(jq -r '.at // "the time before the update"' <<<"$RETURN_RESULT"). The replaced database is kept until the next update; bring it back with --rollback ${snap} --undo-return-data."
  fi
}
