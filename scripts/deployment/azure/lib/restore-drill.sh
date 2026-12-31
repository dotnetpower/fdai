# shellcheck shell=bash disable=SC2034,SC2154
# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1
# Restore drill of the FDAI database: proves that the backups of Azure can be read. Sourced by
# update-console-azure.sh, which finds the installation first.
#
#   --restore-drill plan   shows what would be created, how long it takes and what it costs. Creates nothing
#   --restore-drill run    Azure restores its newest backup into a second server with a private address, a job reads
#                          all of it and compares its tables with the used database, then both are deleted
#   --restore-drill clean  deletes what an interrupted drill of this computer left
#
# The used database is only read. The name of the second server is written down on this computer before it exists,
# and that note goes only after Azure has confirmed that the server and its address are gone. The result is one line:
# FDAI_DRILL_JSON={...}. It names tables and counts, never a stored value.

RESTORE_DRILL=""
DRILL_NOTE="" DRILL_REPORT='{}' DRILL_REPORTED=0 DRILL_SEEN=0 DRILL_STARTED=0
DRILL_REASON=no_result DRILL_USED="" DRILL_INFO="" DRILL_TAG="fdai:temporary=restore-drill"
DRILL_DELETE_TRIES="${FDAI_DRILL_DELETE_TRIES:-90}" DRILL_DELETE_DELAY="${FDAI_DRILL_DELETE_DELAY:-20}"

drill_say() { echo "[update-console-azure] $*"; }

# drill_put <jq filter> [jq arguments]: adds facts to the report.
drill_put() { local f="$1"; shift; DRILL_REPORT="$(jq -c "$@" "$f" <<<"$DRILL_REPORT")"; }

# drill_report <result> <reason>: the only line that the page reads.
drill_report() {
  DRILL_REPORTED=1
  echo "FDAI_DRILL_JSON=$(jq -c --arg m "$RESTORE_DRILL" --arg r "$1" --arg w "${2:-}" '
    {mode: $m, result: $r} + (if $w != "" then {reason: $w} else {} end) + .' <<<"$DRILL_REPORT")"
}

drill_explain() {
  case "$1" in
    self_hosted) echo "this database runs inside the installation. Its copy is tested with --rollback <snapshot> --return-data --dry-run." ;;
    unreadable_address) echo "the address of the database could not be read." ;;
    elsewhere) echo "the database server is not in the resource group of the installation." ;;
    not_ready) echo "the database server is not running." ;;
    no_private_network) echo "the database has no private address, and a copy of all records must not be reachable from outside." ;;
    no_backup) echo "Azure has no backup of the database yet. The first one exists some minutes after the server was created." ;;
    restore_refused) echo "Azure could not restore the backup." ;;
    network) echo "the second server could not get a private address." ;;
    source_unreachable) echo "the second server could not be reached or did not accept the sign-in." ;;
    used_unreachable) echo "the used database did not answer, so nothing could be compared. Check that its server is running." ;;
    unreadable) echo "the restored records could not be read in full." ;;
    tables_missing) echo "tables are missing in the restored database." ;;
    *) echo "the drill ended without a result." ;;
  esac
}

# drill_stop <reason>: ends the drill. The clean-up at the end of the script deletes what exists.
drill_stop() {
  local result=blocked
  [[ "$DRILL_STARTED" -eq 0 ]] || result=failed
  drill_cleanup
  drill_report "$result" "$1"
  echo "ERROR: The restore drill $([[ "$result" == failed ]] && echo "failed" || echo "was not started"), because $(drill_explain "$1") FDAI uses its database as before." >&2
  exit 3
}

# drill_gone <kind> <group> <name>: true only when Azure says that it does not exist. No answer is not an answer.
drill_gone() {
  local out rc=0
  if [[ "$1" == server ]]; then out="$(az postgres flexible-server show -g "$2" -n "$3" -o none </dev/null 2>&1)" || rc=$?
  else out="$(az network private-endpoint show -g "$2" -n "$3" -o none </dev/null 2>&1)" || rc=$?; fi
  [[ "$rc" -ne 0 ]] && grep -qiE 'ResourceNotFound|ResourceGroupNotFound|was not found|could not be found' <<<"$out"
}

# drill_delete <group> <server> <1 when the server was seen>: deletes both and returns 0 when Azure confirms that both are gone.
drill_delete() {
  local group="$1" server="$2" seen="$3" i gone=0 need=1
  [[ "$server" =~ ^[a-z0-9-]{1,48}-drill[0-9]{8}$ ]] || return 1
  # A request that was on its way can still create the server, so it must stay away for a while.
  [[ "$seen" -eq 1 ]] || need=6
  for ((i = 1; i <= DRILL_DELETE_TRIES; i++)); do
    if drill_gone endpoint "$group" "pep-$server"; then
      if drill_gone server "$group" "$server"; then
        gone=$((gone + 1))
        [[ "$gone" -lt "$need" ]] || return 0
        sleep "$DRILL_DELETE_DELAY"
        continue
      fi
    else
      az network private-endpoint delete -g "$group" -n "pep-$server" -o none </dev/null >/dev/null 2>&1 || true
    fi
    gone=0
    # Azure refuses this while it still builds the server, so it is asked again.
    az postgres flexible-server delete -g "$group" -n "$server" --yes -o none </dev/null >/dev/null 2>&1 || true
    drill_gone server "$group" "$server" || sleep "$DRILL_DELETE_DELAY"
  done
  return 1
}

# drill_cleanup: runs at every end of the script, also after a signal.
drill_cleanup() {
  [[ -n "$DRILL_NOTE" && -e "$DRILL_NOTE" ]] || return 0
  # Nothing may end this part early, not even a page that no longer listens.
  trap '' INT TERM HUP PIPE
  update_stage delete
  drill_say "Deleting the temporary database server '${RETURN_SOURCE_SERVER}' and its private address, and checking that both are gone..."
  [[ "$RUNTIME" != "aks" ]] || kubectl -n "$K8S_NAMESPACE" delete secret "$RETURN_SOURCE_SECRET" --ignore-not-found >/dev/null 2>&1 || true
  if drill_delete "$RG" "$RETURN_SOURCE_SERVER" "$DRILL_SEEN"; then
    rm -f "$DRILL_NOTE"
    drill_put '. + {deleted: true}'
    drill_say "Verified: the temporary server and its private address are gone."
  else
    drill_put '. + {deleted: false}'
    echo "WARNING: the temporary database server could not be deleted, and it costs money. Delete it with: az postgres flexible-server delete -g ${RG} -n ${RETURN_SOURCE_SERVER} --subscription ${SUB_ID}" >&2
  fi
  DRILL_NOTE=""
  update_stage ""
}

# drill_end: for a script that ends without a result, for example because a person stopped it.
drill_end() {
  [[ -n "$RESTORE_DRILL" ]] || return 0
  drill_cleanup
  [[ "$DRILL_REPORTED" -eq 1 || "$DRILL_STARTED" -eq 0 ]] || drill_report failed "$([[ "$1" -ge 130 ]] && echo stopped || echo "$DRILL_REASON")"
}

# drill_price: prints dollars per hour for a second server of the same size, or nothing. Azure publishes its prices
# without a sign-in, and only the region and the size are asked for.
drill_price() {
  local region sku short series disk
  region="$(jq -r '.location // "" | ascii_downcase | gsub(" "; "")' <<<"$DRILL_INFO")"
  sku="$(jq -r '.sku.name // ""' <<<"$DRILL_INFO")"
  disk="$(jq -r '.storage.storageSizeGb // 0' <<<"$DRILL_INFO")"
  [[ "$region" =~ ^[a-z0-9]+$ && "$sku" =~ ^Standard_[A-Za-z0-9_]+$ && "$disk" =~ ^[0-9]+$ ]] || return 0
  # The smallest sizes have a short name in capitals, such as B1MS.
  short="${sku#Standard_}" short="${short^^}"
  # Standard_D2ds_v5 belongs to the series Ddsv5.
  series="$(sed -E 's/^Standard_([A-Z]+)[0-9]+([a-z]*)_?(v[0-9]+)?$/\1\2\3/' <<<"$sku")"
  curl --proto '=https' -fsSG --connect-timeout 5 --max-time 15 https://prices.azure.com/api/retail/prices --data-urlencode \
    "\$filter=serviceName eq 'Azure Database for PostgreSQL' and armRegionName eq '${region}' and priceType eq 'Consumption' and (armSkuName eq '${sku}' or armSkuName eq '${short}' or contains(productName, '${series} ') or contains(productName, 'Server Storage'))" 2>/dev/null \
    | jq -r --arg sku "$sku" --arg short "$short" --argjson disk "$disk" '
      [.Items[]? | select(.retailPrice > 0)] as $all
      | ($sku | capture("^Standard_[A-Z]+(?<n>[0-9]+)").n | tonumber) as $cores
      | ([$all[] | select((.armSkuName == $sku or .armSkuName == $short) and .unitOfMeasure == "1 Hour") | .retailPrice] | min) as $exact
      | ([$all[] | select((.skuName == "vCore" or .skuName == "1 vCore") and .unitOfMeasure == "1 Hour") | .retailPrice] | min) as $core
      | ([$all[] | select(.meterName == "Storage Data Stored") | .retailPrice] | min) as $gb
      | ($exact // (if $core then $core * $cores else null end)) as $compute
      # The private address costs one cent an hour.
      | if $compute and $gb then ($compute + $gb * $disk / 730 + 0.01) * 1000 | ceil / 1000 else empty end' 2>/dev/null || true
}

# drill_look: finds the used server and refuses what cannot be tested safely. It only reads.
drill_look() {
  local dsn host endpoint price
  dsn="$(read_db_url 2>/dev/null || true)"
  host="$(database_host_of "$dsn")"
  unset dsn
  [[ -n "$host" ]] || drill_stop unreadable_address
  [[ "${host,,}" == *".${FDAI_PG_DNS_SUFFIX,,}" ]] || drill_stop self_hosted
  DRILL_USED="${host%%.*}"
  DRILL_INFO="$(az postgres flexible-server show -g "$RG" -n "$DRILL_USED" -o json </dev/null 2>/dev/null)" && [[ -n "$DRILL_INFO" ]] || drill_stop elsewhere
  [[ "$(jq -r '.state // ""' <<<"$DRILL_INFO")" == Ready ]] || drill_stop not_ready
  RETURN_AT="$(jq -rn 'now - 600 | floor | todate')"
  jq -e --arg at "$RETURN_AT" '(.backup.earliestRestoreDate // "9999") | .[0:19] <= $at[0:19]' <<<"$DRILL_INFO" >/dev/null || drill_stop no_backup
  endpoint="$(az network private-endpoint list -g "$RG" -o json </dev/null 2>/dev/null | jq -r --arg id "$(jq -r .id <<<"$DRILL_INFO")" '
    [.[] | select(any(.privateLinkServiceConnections[]?; (.privateLinkServiceId | ascii_downcase) == ($id | ascii_downcase))) | .name][0] // empty' 2>/dev/null)" || endpoint=""
  [[ -n "$endpoint" ]] || drill_stop no_private_network
  RETURN_SOURCE_SERVER="$(printf '%.48s' "$DRILL_USED")-drill$(date -u +%m%d%H%M)"
  price="$(drill_price)"
  drill_put '. + {used: $i.name, sku: $i.sku.name, disk_gb: $i.storage.storageSizeGb, region: $i.location, at: $at, server: $s, endpoint: "pep-\($s)",
      hourly_usd: ($p | tonumber? // null), minutes: [10, 60]}' --argjson i "$DRILL_INFO" --arg at "$RETURN_AT" --arg s "$RETURN_SOURCE_SERVER" --arg p "$price"
}

# drill_leftovers: temporary servers that still exist here, except the one of this run.
drill_leftovers() {
  az postgres flexible-server list -g "$RG" -o json </dev/null 2>/dev/null \
    | jq -c --arg own "$RETURN_SOURCE_SERVER" '[.[]? | select(.tags["fdai:temporary"] == "restore-drill" and .name != $own) | .name]' 2>/dev/null || echo '[]'
}

# drill_clean: deletes what interrupted drills of this computer left in this resource group.
drill_clean() {
  local note server pid seen left=0 found=0
  for note in "$(fdai_secure_state_dir restore-drills)"/*.json; do
    [[ -e "$note" ]] || continue
    jq -e --arg rg "$RG" --arg s "$SUB_ID" '(.resource_group | ascii_downcase) == ($rg | ascii_downcase) and (.subscription_id | ascii_downcase) == ($s | ascii_downcase)' "$note" >/dev/null 2>&1 || continue
    server="$(jq -r '.server // ""' "$note")" pid="$(jq -r '.pid // 0' "$note")"
    # A drill that still runs deletes its server by itself.
    if [[ "$pid" =~ ^[1-9][0-9]*$ ]] && ps -ww -p "$pid" -o args= 2>/dev/null | grep -q restore-drill; then continue; fi
    found=1
    drill_say "An earlier restore drill ended early. Deleting its temporary server '${server}'..."
    # Azure can still be creating a server whose drill was killed a moment ago.
    seen="$(jq -r 'if (now - (.created_at | fromdate)) > 900 then 1 else 0 end' "$note" 2>/dev/null || echo 0)"
    if drill_delete "$RG" "$server" "$seen"; then
      rm -f "$note"
      drill_say "Verified: '${server}' and its private address are gone."
    else
      left=1
      echo "WARNING: '${server}' could not be deleted, and it costs money. Delete it with: az postgres flexible-server delete -g ${RG} -n ${server} --subscription ${SUB_ID}" >&2
    fi
  done
  drill_put '. + {found: ($f == "1"), deleted: ($l == "0")}' --arg f "$found" --arg l "$left"
  return "$left"
}

# drill_plan: what the page shows before a person starts the drill.
drill_plan() {
  drill_look
  drill_put '. + {leftovers: $l}' --argjson l "$(drill_leftovers)"
  drill_report ready
  drill_say "A restore drill would create the server '${RETURN_SOURCE_SERVER}' ($(jq -r '"\(.sku), \(.disk_gb) GiB, about \(if .hourly_usd then "\(.hourly_usd) USD an hour" else "an unknown price" end)"' <<<"$DRILL_REPORT")) and a private address for it, and delete both. It usually takes 10 to 60 minutes. Nothing was changed."
}

# drill_run: the drill itself. MIGRATOR_IMAGE_REF is the signed image that holds the PostgreSQL programs.
drill_run() {
  local began
  drill_clean || drill_stop no_result
  DRILL_REPORT='{}'
  drill_look
  prepare_migrator_image
  [[ -n "$MIGRATOR_IMAGE_REF" ]] || drill_stop no_result
  DRILL_NOTE="$(fdai_secure_state_dir restore-drills)/${RETURN_SOURCE_SERVER}.json"
  (umask 077; jq -n --arg s "$SUB_ID" --arg g "$RG" --arg n "$RETURN_SOURCE_SERVER" --arg at "$(date -u +%Y-%m-%dT%H:%M:%SZ)" --argjson pid "$$" \
    '{schema: "fdai.restore-drill.v1", subscription_id: $s, resource_group: $g, server: $n, pid: $pid, created_at: $at}' > "$DRILL_NOTE")
  DRILL_STARTED=1
  began=$SECONDS
  update_stage restore
  DRILL_REASON=restore_refused
  return_restore_server "$DRILL_USED" "$RETURN_AT"
  DRILL_REASON=no_result
  drill_put '. + {restore_secs: $s}' --argjson s "$((SECONDS - began))"
  update_stage read
  drill_say "Reading all restored records and comparing the tables with the used database, which is only read..."
  run_database_job restore-drill
  drill_put '. + ($r | {tables, rows, mb, missing, empty}) + {total_secs: $s}' --argjson r "$RETURN_RESULT" --argjson s "$((SECONDS - began))"
  drill_cleanup
  drill_report ok
  drill_say "Verified: the backup of ${RETURN_AT} was restored and read in full: $(jq -r '"\(.rows) records in \(.tables) tables, ready after \((.total_secs / 60) | ceil) minutes"' <<<"$DRILL_REPORT")."
}

# drill_restored: called when Azure has built the second server. No public address may reach it, and it says what it is.
drill_restored() {
  DRILL_SEEN=1 DRILL_REASON=network
  az postgres flexible-server update -g "$RG" -n "$RETURN_SOURCE_SERVER" --public-access Disabled --tags "$DRILL_TAG" -o none </dev/null >/dev/null 2>&1 || true
  [[ "$(az postgres flexible-server show -g "$RG" -n "$RETURN_SOURCE_SERVER" --query network.publicNetworkAccess -o tsv </dev/null 2>/dev/null)" == Disabled ]] || drill_stop network
}
