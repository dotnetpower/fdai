# shellcheck shell=bash
# The database part of an update, on the side of the updater. The check itself runs next to the database (see
# database-guard.sh). This file reads what only Azure knows (disk size and free space of a managed server),
# enlarges that disk when a person asked for it, and reads what the database job printed.
#
# DB_SERVER is empty for a database that runs in the installation itself.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

DB_SERVER="" DB_DISK_GB="" DB_FREE_MB="" DB_RESERVE_MB="" DB_AUTOGROW="" DB_RESULT="" DB_LOG="" DB_BACKUP_COMMAND=""
# Disk sizes that every managed server offers. A disk can only grow.
FDAI_DB_DISK_SIZES="32 64 128 256 512 1024 2048 4096 8192 16384 32767"

# fdai_db_server_facts <resource group> <server>: unknown values stay empty.
fdai_db_server_facts() {
  local info bytes
  DB_SERVER="$2" DB_DISK_GB="" DB_FREE_MB="" DB_RESERVE_MB="" DB_AUTOGROW=""
  info="$(az postgres flexible-server show -g "$1" -n "$2" -o json 2>/dev/null)" && [[ -n "$info" ]] || return 0
  DB_DISK_GB="$(jq -r '.storage.storageSizeGb // empty' <<<"$info" 2>/dev/null || true)"
  DB_AUTOGROW="$(jq -r '.storage.autoGrow // empty' <<<"$info" 2>/dev/null || true)"
  [[ "$DB_DISK_GB" =~ ^[0-9]+$ ]] || { DB_DISK_GB=""; return 0; }
  # Azure makes a server read-only when 5 percent or 5 GiB of the disk are left, whichever is more.
  DB_RESERVE_MB=$((DB_DISK_GB * 1024 / 20))
  [[ "$DB_RESERVE_MB" -ge 5120 ]] || DB_RESERVE_MB=5120
  bytes="$(az monitor metrics list --resource "$(jq -r .id <<<"$info")" --metric storage_free --aggregation Average \
    --interval PT5M --offset 1h -o json 2>/dev/null | jq -r '[.value[]?.timeseries[]?.data[]? | .average | select(. != null)] | last // empty | floor' 2>/dev/null || true)"
  [[ ! "$bytes" =~ ^[0-9]+$ ]] || DB_FREE_MB=$((bytes / 1048576))
}

# fdai_db_next_disk <missing MiB>: the smallest size that is larger than now and has room for it.
fdai_db_next_disk() {
  local size want=$((DB_DISK_GB + ($1 + 1023) / 1024))
  for size in $FDAI_DB_DISK_SIZES; do
    if [[ "$size" -gt "$DB_DISK_GB" && "$size" -ge "$want" ]]; then echo "$size"; return 0; fi
  done
}

# fdai_db_grow_disk <resource group> <GiB>: enlarges the disk of the managed server. No data moves and nothing is lost.
fdai_db_grow_disk() {
  local before="$DB_DISK_GB" free="$DB_FREE_MB" err=""
  if [[ -z "$DB_SERVER" ]]; then
    echo "ERROR: --grow-database-disk works only for Azure Database for PostgreSQL. This database runs in the installation itself." >&2
    return 1
  fi
  if [[ -z "$before" ]]; then
    echo "ERROR: the disk size of '${DB_SERVER}' could not be read, so it was not changed." >&2
    return 1
  fi
  if [[ "$before" -ge "$2" ]]; then
    echo "[${FDAI_LOG_TAG}] The disk of '${DB_SERVER}' already has ${before} GiB."
    return 0
  fi
  echo "[${FDAI_LOG_TAG}] Enlarging the disk of '${DB_SERVER}' from ${before} to $2 GiB..."
  if ! err="$(az postgres flexible-server update -g "$1" -n "$DB_SERVER" --storage-size "$2" --yes -o none 2>&1 >/dev/null </dev/null)"; then
    echo "ERROR: Azure did not enlarge the disk of '${DB_SERVER}': $(tail -n 3 <<<"$err" | cut -c1-500)" >&2
    return 1
  fi
  fdai_db_server_facts "$1" "$DB_SERVER"
  if [[ -z "$DB_DISK_GB" || "$DB_DISK_GB" -lt "$2" ]]; then
    echo "ERROR: Azure accepted the larger disk of '${DB_SERVER}', but it still reports ${DB_DISK_GB:-an unknown size} GiB." >&2
    return 1
  fi
  # The metric lags behind, so the known space plus what was added is the better value.
  [[ -z "$free" ]] || DB_FREE_MB=$((free + (DB_DISK_GB - before) * 1024))
  echo "[${FDAI_LOG_TAG}] Verified: the disk of '${DB_SERVER}' has ${DB_DISK_GB} GiB."
}

# fdai_db_job_env <check|update> <accept 0|1> <without backup 0|1>: the settings of the database job as a JSON array of {name, value}.
fdai_db_job_env() {
  jq -cn --arg mode "$1" --arg accept "$2" --arg nobackup "$3" --arg free "$DB_FREE_MB" --arg reserve "$DB_RESERVE_MB" '
    [{name: "FDAI_DB_GUARD", value: $mode}, {name: "FDAI_DB_ACCEPT", value: $accept}, {name: "FDAI_DB_NO_BACKUP", value: $nobackup},
     {name: "FDAI_DB_FREE_MB", value: $free}, {name: "FDAI_DB_RESERVE_MB", value: $reserve}] | map(select(.value != ""))'
}

# fdai_db_aca_log <job> <execution> [tries] [container] [text that ends the waiting]: sets DB_LOG to what the job printed. Azure shows it only after a
# while, and a closed network can block the first of the two ways to read it.
fdai_db_aca_log() {
  local job="$1" exec="${2//[^a-zA-Z0-9_-]/}" tries="${3:-12}" container="${4:-pg-migrator}" mark="${5:-FDAI_DATABASE_JSON=}" i workspace="" q
  DB_LOG=""
  for ((i = 1; i <= tries; i++)); do
    DB_LOG="$(az containerapp job logs show -g "$RG" -n "$job" --execution "$exec" --container "$container" --tail 100 --format text </dev/null 2>/dev/null || true)"
    if [[ "$DB_LOG" != *"$mark"* ]]; then
      [[ -n "$workspace" ]] || workspace="$(az containerapp env show --ids "$ACA_ENV_ID" --query properties.appLogsConfiguration.logAnalyticsConfiguration.customerId -o tsv </dev/null 2>/dev/null || true)"
      if [[ "$workspace" =~ ^[0-9a-fA-F-]{36}$ ]]; then
        q="ContainerAppConsoleLogs_CL | where TimeGenerated > ago(6h) and ContainerGroupName_s startswith '${exec}' | order by TimeGenerated desc | take 100 | order by TimeGenerated asc | project Log_s"
        q="$(az rest --method POST --resource https://api.loganalytics.io --uri "https://api.loganalytics.io/v1/workspaces/${workspace}/query" \
          --headers "Content-Type=application/json" --body "$(jq -cn --arg q "$q" '{query: $q}')" -o json </dev/null 2>/dev/null | jq -r '.tables[0].rows[]?[0]' 2>/dev/null || true)"
        [[ -z "$q" ]] || DB_LOG="$q"
      fi
    fi
    [[ "$DB_LOG" != *"$mark"* ]] || return 0
    [[ "$i" -ge "$tries" ]] || sleep "${FDAI_DB_LOG_DELAY:-10}"
  done
}

# fdai_db_progress <log text>: repeats the newest progress line of the job once.
_FDAI_DB_PROGRESS_SEEN=""
fdai_db_progress() {
  local line
  line="$(grep -oE 'FDAI_DB_PROGRESS=[0-9]+/[0-9]+ [A-Za-z0-9_./-]+' <<<"$1" | tail -n 1 || true)"
  [[ -n "$line" && "$line" != "$_FDAI_DB_PROGRESS_SEEN" ]] || return 0
  _FDAI_DB_PROGRESS_SEEN="$line"
  echo "$line"
}

# fdai_db_read_result: takes the result out of DB_LOG, adds what Azure knows, and prints it for the Lifecycle Hub.
fdai_db_read_result() {
  local line grow="" missing
  DB_RESULT=""
  line="$(sed -n 's/^.*FDAI_DATABASE_JSON=//p' <<<"$DB_LOG" | tail -n 1)"
  [[ -n "$line" ]] && jq -e 'type == "object" and (.result | type == "string")' <<<"$line" >/dev/null 2>&1 || return 1
  if [[ -n "$DB_SERVER" && -n "$DB_DISK_GB" && "$(jq -r '.reason // empty' <<<"$line")" =~ ^(disk|read_only)$ ]]; then
    missing="$(jq -r '(.need_mb // 0) + (.reserve_mb // 0) - (.free_mb // 0) | if . < 0 then 0 else . end' <<<"$line")"
    grow="$(fdai_db_next_disk "$missing")"
  fi
  DB_RESULT="$(jq -c --arg server "$DB_SERVER" --arg disk "$DB_DISK_GB" --arg auto "$DB_AUTOGROW" --arg grow "$grow" --arg backup "${DB_BACKUP_COMMAND:-}" '
    . + {managed: ($server != "")}
    + (if $backup != "" then {backup_command: $backup} else {} end)
    + (if $disk != "" then {disk_gb: ($disk | tonumber), autogrow: ($auto == "Enabled")} else {} end)
    + (if $grow != "" then {grow_to_gb: ($grow | tonumber)} else {} end)' <<<"$line")"
  echo "FDAI_DATABASE_JSON=${DB_RESULT}"
}

# fdai_db_explain: one line for a person about DB_RESULT, in the words of the terminal.
fdai_db_explain() {
  local where
  where="$(jq -r '[(if .table then "table \(.table)" else empty end), (if .rule then "rule \(.rule)" else empty end), (if .file then "file \(.file)" else empty end)] | join(", ") | if . == "" then "" else " (\(.))" end' <<<"$DB_RESULT")"
  case "$(jq -r '.reason // empty' <<<"$DB_RESULT")" in
    data_conflict) echo "stored rows do not fit a rule of the new version${where}. Correct these rows, then start again." ;;
    structure_conflict) echo "the database is not as the installed version made it${where}. Somebody changed it by hand, or an earlier change was not recorded." ;;
    disk)
      if [[ -z "$DB_SERVER" ]]; then
        echo "the volume of the database has too little free space$(jq -r '" (\(.free_mb // "?") MiB free, \((.need_mb // 0) + (.reserve_mb // 0)) MiB needed)"' <<<"$DB_RESULT"). Enlarge the volume, then start again."
      else
        echo "the disk of the database has too little free space$(jq -r '" (\(.free_mb // "?") MiB free, \((.need_mb // 0) + (.reserve_mb // 0)) MiB needed)" + (if .grow_to_gb then ". Start again with --grow-database-disk \(.grow_to_gb)" else "" end)' <<<"$DB_RESULT")."
      fi ;;
    read_only) echo "the database accepts no changes now, usually because its disk is almost full$(jq -r 'if .grow_to_gb then ". Start again with --grow-database-disk \(.grow_to_gb)" else "" end' <<<"$DB_RESULT")." ;;
    needs_consent) echo "the new version removes stored data or something that the earlier version still uses: $(jq -r '[((.removes // [])[] | "\(.table)\(if .rows then " (\(.rows) rows)" else "" end)"), ((.breaks_old // [])[])] | unique | join(", ")' <<<"$DB_RESULT"). If that is right, start again with --accept-database-changes." ;;
    no_backup) jq -r '"no backup of the database can be made before the change"
      + (if .backup == "no_room" then ", because its volume has too little free space (\(.free_mb // 0) MiB free, \((.backup_mb // 0) + (.need_mb // 0) + (.reserve_mb // 0)) MiB needed)" else "" end)
      + ". Enlarge the volume, then start again."
      + (if (.removes // []) == [] then " To change the database without a backup, start again with --without-database-backup." else " This update removes stored data, so it does not run without a backup." end)' <<<"$DB_RESULT" ;;
    busy) echo "other work kept a table locked for too long${where}. Start again at a quieter time. The update continues where it stopped." ;;
    running) echo "another change of the same database is still running. Wait until it ends, then start again." ;;
    stopped) echo "the database job was stopped before it finished. Changes that were finished stay." ;;
    permission) echo "the database user may not make this change${where}." ;;
    unreachable) echo "the database did not answer or closed the connection${where}. Check that it runs, then start again." ;;
    *) echo "the database could not be changed${where}." ;;
  esac
}
