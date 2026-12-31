# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1
# The database job of an update: migrator image, check, restore point, migrations, and going back to the state
# before an update. It is sourced by update-console-azure.sh and uses its variables.
# shellcheck shell=bash disable=SC2034,SC2154
MIGRATOR_IMAGE_REF=""

# Azure copies the images server-side, so a registry without public network access stays private.
import_failed_hint() {
  [[ "${TARGET_ACR_PUBLIC_ACCESS,,}" == "disabled" ]] || return 0
  echo "[update-console-azure] No app or database was changed. The registry has no public network access, so it must allow trusted Azure services. If it does not, run this command and start the update again:" >&2
  echo "  az acr update -g ${TARGET_ACR_RG} -n ${TARGET_ACR_NAME} --allow-trusted-services true" >&2
}

# prepare_migrator_image: sets MIGRATOR_IMAGE_REF to an image that the installation can pull.
prepare_migrator_image() {
  local mig_repo mig_dg
  if [[ -z "${TARGET_DIGESTS[pg-migrator]:-}" ]]; then
    if [[ "${ALLOW_UNSIGNED:-0}" == "1" ]]; then
      echo "[update-console-azure] WARNING: release '${RESOLVED_VERSION}' has no digest-pinned pg-migrator; skipping automated migration (mutable tag fallback disabled)." >&2
      return 0
    fi
    echo "ERROR: release '${RESOLVED_VERSION}' is missing a digest-pinned pg-migrator image (refusing mutable tag fallback; pass --skip-migrations or --allow-unsigned)." >&2
    exit 1
  fi
  mig_repo="${TARGET_REPOS[pg-migrator]}"
  mig_dg="${TARGET_DIGESTS[pg-migrator]}"
  if [[ "$USE_DIRECT_PULL" -ne 0 ]]; then
    MIGRATOR_IMAGE_REF="${SOURCE_REGISTRY}/${mig_repo}@${mig_dg}"
    return 0
  fi
  echo "[update-console-azure] Importing DB migrator ${SOURCE_REGISTRY}/${mig_repo}@${mig_dg} -> ${TARGET_ACR_NAME}/${mig_repo}:${RESOLVED_VERSION}..."
  if ! az acr import -n "$TARGET_ACR_NAME" \
    --source "${SOURCE_REGISTRY}/${mig_repo}@${mig_dg}" \
    -t "${mig_repo}:${RESOLVED_VERSION}" \
    --force -o none; then
    echo "ERROR: failed to import signed DB migrator ${SOURCE_REGISTRY}/${mig_repo}@${mig_dg}." >&2
    import_failed_hint
    exit 1
  fi
  MIGRATOR_IMAGE_REF="${TARGET_ACR_LOGIN}/${mig_repo}@${mig_dg}"
}

# finish_database_job <check|update> <1 when the job succeeded> <delete command...>: reports DB_LOG and ends the
# script when the database cannot be updated. A stopped check changed nothing, so its job has no value any more.
finish_database_job() {
  local mode="$1" ok="$2" result
  shift 2
  if [[ "$mode" == return* || "$mode" == restore-drill ]]; then
    finish_return_job "$mode" "$ok" "$@"
    return 0
  fi
  if ! fdai_db_read_result; then
    [[ "$ok" -eq 1 && "$mode" == "update" ]] && return 0
    if [[ "$ok" -eq 1 ]]; then
      "$@" >/dev/null 2>&1 || true
      echo "ERROR: the database was checked, but the result could not be read from the logs of the job. The update makes the same check before it changes anything." >&2
      exit 1
    fi
    return 0
  fi
  result="$(jq -r .result <<<"$DB_RESULT")"
  if [[ "$result" == "blocked" ]]; then
    "$@" >/dev/null 2>&1 || true
    echo "ERROR: The database was not changed, because $(fdai_db_explain)" >&2
    exit 3
  elif [[ "$result" == "failed" ]]; then
    echo "ERROR: A database change failed and was undone, because $(fdai_db_explain) The apps were not changed, and the next update continues at this change." >&2
  fi
  case "$(jq -r '.backup // empty' <<<"$DB_RESULT")" in
    done) echo "[update-console-azure] Verified: the database was copied to /var/lib/postgresql/data/fdai-pre-update.dump on its own volume before the change, and the copy was read back." ;;
    no_room | failed) echo "[update-console-azure] WARNING: the database $([[ "$mode" == check ]] && echo "will be updated" || echo "was updated") without a backup, because $([[ "$(jq -r .backup <<<"$DB_RESULT")" == no_room ]] && echo "its volume has too little space for one" || echo "making it failed"). No stored data $([[ "$mode" == check ]] && echo "is" || echo "was") removed." >&2 ;;
    *) if [[ "$mode" == check ]] && jq -e '.pending == 0 and .managed != true and .result == "ok"' >/dev/null <<<"$DB_RESULT"; then
        echo "[update-console-azure] The database needs no change. The update still keeps a copy of it first."
      fi ;;
  esac
}

database_job_mark() { [[ "$1" == return* || "$1" == restore-drill ]] && echo FDAI_RETURN_JSON= || echo FDAI_DATABASE_JSON=; }
database_job_word() { case "$1" in check) echo check ;; return*) echo return ;; restore-drill) echo drill ;; *) echo migration ;; esac; }

database_job_env() {
  fdai_db_job_env "$1" "$ACCEPT_DATABASE_CHANGES" "$WITHOUT_DATABASE_BACKUP" | jq -c --arg at "${RETURN_AT:-}" --arg expect "${RETURN_EXPECT:-}" '
    . + ([{name: "FDAI_RETURN_AT", value: $at}, {name: "FDAI_RETURN_EXPECT", value: $expect}] | map(select(.value != "")))'
}

# run_database_job <check|update|return-check|return|return-undo|restore-drill>
run_database_job() {
  if [[ "$RUNTIME" == "aca" ]]; then
    run_aca_migration_job "$MIGRATOR_IMAGE_REF" "$1"
  else
    run_aks_migration_job "$MIGRATOR_IMAGE_REF" "$1"
  fi
}

# start_app_url <app>: the address of the Azure API that starts a stopped Container App. Azure CLI has no command for it.
start_app_url() {
  printf '%s' "${ARM}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/containerApps/$1/start?api-version=2025-01-01"
}

# stopped_database_app <host>: the name of the app that holds the database, when somebody stopped it.
stopped_database_app() {
  local row
  [[ "$RUNTIME" == "aca" && ( "$1" != *.* || "$1" == *.azurecontainerapps.io ) ]] || return 0
  for row in "${FDAI_MANUAL_CHANGES[@]}"; do
    jq -r --arg n "${1%%.*}" 'select(.code == "app_stopped" and .name == $n) | .name' <<<"$row"
  done
}

# The image that runs now is in the registry already, so the check copies nothing. The Console image holds curl.
preview_pull() {
  local comp image=""
  if [[ "$CHECK_PULL" -ne 1 || "$RUNTIME" != "aca" ]]; then
    fdai_pull_report not_checked "$([[ "$RUNTIME" == "aca" ]] && echo not_asked || echo runtime)"
    return 0
  fi
  for comp in "${!T_COMP[@]}"; do
    [[ "${T_COMP[$comp]}" != "console-v1" ]] || image="${T_CUR_IMG[$comp]}"
  done
  if [[ -z "$image" ]] || ! fdai_pull_possible "$image"; then
    fdai_pull_report not_checked no_image
    return 0
  fi
  update_stage network
  echo "[update-console-azure] Trying whether the apps can get an image through their network. The test job is deleted afterwards."
  if ! fdai_pull_check run "$image"; then
    echo "ERROR: the update would fail, because Azure could not get an image through the network of the apps. Nothing was changed." >&2
    exit 3
  fi
  update_stage ""
}

# The preview has read what Azure knows about the disk. The check runs only when a person asked for it.
preview_database() {
  local host dsn stopped start
  [[ "$SKIP_MIGRATIONS" -eq 0 && "$ALL_ALREADY_CURRENT" -eq 0 ]] || return 0
  dsn="$(read_db_url 2>/dev/null || true)"
  host="$(database_host_of "$dsn")"
  # Shown on the page of the Lifecycle Hub. It never holds the password.
  [[ -z "$host" ]] || DB_BACKUP_COMMAND="$(self_hosted_backup_command "$dsn" "$host")"
  unset dsn
  stopped="$(stopped_database_app "$host")"
  if [[ -n "$stopped" ]]; then
    # Nothing can look into a stopped database, and a backup command would fail. The update starts it by itself.
    start="az rest --method post --url \"$(start_app_url "$stopped")\""
    jq -cnr --arg c "$start" --arg b "$DB_BACKUP_COMMAND" --argjson check "$CHECK_DATABASE" '
      {managed: false, stopped: true, start_command: $c}
      + (if $check == 1 then {mode: "check", result: "blocked", reason: "stopped"} else {mode: "plan", result: "not_checked"} end)
      + (if $b != "" then {backup_command: $b} else {} end) | "FDAI_DATABASE_JSON=" + tojson'
    if [[ "$CHECK_DATABASE" -eq 1 ]]; then
      echo "ERROR: the database app '${stopped}' is stopped, so its data cannot be checked. Nothing was changed. Start it, then check again: ${start}" >&2
      exit 3
    fi
    echo "[update-console-azure] The database app '${stopped}' is stopped. The update starts it before anything else. To start it now: ${start}"
    return 0
  fi
  [[ "${host,,}" != *".${FDAI_PG_DNS_SUFFIX,,}" ]] || fdai_db_server_facts "$RG" "${host%%.*}"
  if [[ "$CHECK_DATABASE" -eq 1 ]]; then
    update_stage database
    echo "[update-console-azure] Checking the database with the changes of release '${RESOLVED_VERSION}'. Everything the check does is rolled back."
    if [[ -n "$GROW_DATABASE_DISK" && -n "$DB_DISK_GB" && "$GROW_DATABASE_DISK" -gt "$DB_DISK_GB" ]]; then
      # The disk grows only in the update itself, so the check counts the space that it will add.
      [[ -z "$DB_FREE_MB" ]] || DB_FREE_MB=$((DB_FREE_MB + (GROW_DATABASE_DISK - DB_DISK_GB) * 1024))
      DB_DISK_GB="$GROW_DATABASE_DISK"
    fi
    prepare_migrator_image
    [[ -n "$MIGRATOR_IMAGE_REF" ]] || return 0
    run_database_job check
    DB_CHECK_JOB_DELETE=()
    update_stage ""
  elif [[ -n "$host" ]]; then
    jq -cn --arg server "$DB_SERVER" --arg disk "$DB_DISK_GB" --arg free "$DB_FREE_MB" --arg auto "$DB_AUTOGROW" --arg backup "$DB_BACKUP_COMMAND" '
      {mode: "plan", result: "not_checked", managed: ($server != "")}
      + (if $disk != "" then {disk_gb: ($disk | tonumber), autogrow: ($auto == "Enabled")} else {} end)
      + (if $backup != "" then {backup_command: $backup} else {} end)
      + (if $free != "" then {free_mb: ($free | tonumber)} else {} end) | "FDAI_DATABASE_JSON=" + tojson' -r
  fi
}

# database_host_of <dsn>: prints the host only. An address of an unexpected form prints nothing, because a
# wrong guess could show a part of the password.
database_host_of() {
  [[ "$1" =~ ^postgres(ql)?://[^/?#@]+@([A-Za-z0-9.-]+)(:[0-9]+)?([/?]|$) ]] || return 0
  printf '%s' "${BASH_REMATCH[2]}"
}

read_db_url() {
  if [[ "$RUNTIME" == "aca" ]]; then
    local ref_app="${APP_NAMES[core-control-plane]:-${APP_NAMES[operator-service]:-${APP_NAMES[console-v1]:-}}}"
    [[ -n "$ref_app" ]] || return 1
    az_read containerapp secret show -g "$RG" -n "$ref_app" --secret-name fdai-database-url --query value -o tsv
  else
    fdai_kv_aks_first_value "$K8S_NAMESPACE" FDAI_DATABASE_URL fdai-kv-core fdai-kv-operator fdai-kv-console fdai-db-secret
  fi
}

# Name of the Kubernetes Secret that holds the database URL. The running apps keep an fdai-kv-* Secret alive.
aks_db_secret_name() {
  local name
  for name in fdai-kv-core fdai-kv-operator fdai-kv-console; do
    if kubectl -n "$K8S_NAMESPACE" get secret "$name" >/dev/null 2>&1; then
      printf '%s' "$name"
      return 0
    fi
  done
  printf 'fdai-db-secret'
}

pg_dump_from_dsn() {
  # pg_dump_from_dsn <dsn> <out-file>  (credentials only via a 0600 PGPASSFILE, never argv)
  local dsn="$1" out="$2" rest creds hostpart user pass hostport host port db passfile rc=0
  rest="${dsn#*://}"; creds="${rest%%@*}"; hostpart="${rest#*@}"
  user="${creds%%:*}"; pass="${creds#*:}"
  hostport="${hostpart%%/*}"; host="${hostport%%:*}"
  port=5432; [[ "$hostport" == *:* ]] && port="${hostport##*:}"
  db="${hostpart#*/}"; db="${db%%\?*}"
  user="$(printf '%b' "${user//%/\\x}")"; pass="$(printf '%b' "${pass//%/\\x}")"
  passfile="$(mktemp "${TMPDIR:-/tmp}/.fdai-update-pgpass-XXXXXX")"
  TEMP_FILES+=("$passfile")
  chmod 600 "$passfile"
  pass="${pass//\\/\\\\}"; pass="${pass//:/\\:}"
  printf '%s:%s:%s:%s:%s\n' "$host" "$port" "$db" "$user" "$pass" > "$passfile"
  unset pass
  env PGPASSFILE="$passfile" PGHOST="$host" PGPORT="$port" PGUSER="$user" PGDATABASE="$db" \
    PGSSLMODE="${FDAI_UPDATE_PGSSLMODE:-require}" pg_dump --format=custom --no-owner --no-privileges --file="$out" || rc=$?
  rm -f "$passfile"
  return "$rc"
}

# Prints the command that backs up a database that runs in the installation itself. It accepts
# connections only from inside, so pg_dump on this machine usually cannot reach it.
record_db_restore_point() {
  local db_url host pitr dump_file backup_cmd=""
  if ! db_url="$(read_db_url)" || [[ -z "$db_url" ]]; then
    echo "ERROR: could not read the database URL to record a restore point; aborting before migrations (pass --skip-migrations only if schema is already compatible)." >&2
    exit 1
  fi
  host="${db_url#*://}"; host="${host##*@}"; host="${host%%[:/?]*}"; host="${host,,}"
  pitr="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  snapshot_set pitr_restore_point "$pitr"
  snapshot_set database_server "$host"
  if [[ "$host" == *".${FDAI_PG_DNS_SUFFIX,,}" ]]; then
    echo "[update-console-azure] PITR restore point recorded before migrations: ${pitr} (az postgres flexible-server restore --source-server ${host%%.*} --restore-time ${pitr} ...)."
    # Before the migrations, because new indexes need room.
    fdai_pg_enable_storage_growth "$RG" "${host%%.*}"
    fdai_db_server_facts "$RG" "${host%%.*}"
    [[ -z "$GROW_DATABASE_DISK" ]] || fdai_db_grow_disk "$RG" "$GROW_DATABASE_DISK" || exit 1
  else
    [[ -z "$GROW_DATABASE_DISK" ]] || fdai_db_grow_disk "$RG" "$GROW_DATABASE_DISK" || exit 1
    backup_cmd="$(self_hosted_backup_command "$db_url" "$host")"
    echo "[update-console-azure] The database '${host}' runs inside the installation. A copy of it is made on its own volume and read back before anything changes (${pitr})."
  fi
  if [[ "$PRE_MIGRATION_DUMP" -eq 1 ]]; then
    command -v pg_dump >/dev/null 2>&1 || { echo "ERROR: --pre-migration-dump requires pg_dump on PATH." >&2; exit 2; }
    dump_file="${SNAPSHOT_FILE%.json}.pre-migration.dump"
    echo "[update-console-azure] Taking pre-migration pg_dump to ${dump_file} (0600)..."
    if ! (umask 077; pg_dump_from_dsn "$db_url" "$dump_file"); then
      echo "ERROR: pre-migration pg_dump failed; aborting before migrations (no schema changes applied)." >&2
      if [[ -n "$backup_cmd" ]]; then
        echo "This database accepts connections only from inside the installation. Run this command, then update again without --pre-migration-dump: ${backup_cmd}" >&2
      fi
      exit 1
    fi
    chmod 600 "$dump_file"
    snapshot_set pre_migration_dump "$dump_file"
  fi
  unset db_url
}

# Migrator command: prebuilt images bake /tmp/fdai-migrations.sql plus an older entrypoint that
# replays the whole bundle (which fails on any existing database), so every job overrides the
# entrypoint with the ledger runner from lib/az-common.sh. It applies each migration file at most
# once, in its own transaction, recorded in public.fdai_schema_migrations.

# Azure names no address when a firewall stops the sign-in that comes before an image pull. With a default
# route to a firewall this is the usual cause, so name the address in words that the Lifecycle Hub lists.
refused_pull_host() { # refused_pull_host <what Azure said>: prints the address, or fails for another cause
  [[ "$RUNTIME" == "aca" && -n "${MC_NET_HOP:-}" ]] || return 1
  grep -qiE "$FDAI_PULL_REFUSED" <<<"$1" || return 1
  local host="${FDAI_AAD_ENDPOINT:-https://login.microsoftonline.com}"
  host="${host#https://}"
  printf '%s' "${host%%/*}"
}

print_refused_pull() { # print_refused_pull <what Azure said>
  local host
  host="$(refused_pull_host "$1")" || return 0
  echo "ERROR: Azure Container Apps could not pull the image, most likely because it failed to connect to ${host} through the firewall ${MC_NET_HOP}. Allow TCP 443 to this address from the FDAI network." >&2
}

# aca_put_job <name> <ARM body>: creates a manual job and sets JOB_PROV, JOB_ERROR and JOB_ATTEMPTS. The body reaches
# Azure via stdin, because it can hold a secret.
# Azure checks the image when it creates the job, and a closed registry can refuse single pulls while its
# private address is not known everywhere. The job has not started yet, so sending it again is safe.
JOB_PROV="" JOB_ERROR="" JOB_ATTEMPTS=0
aca_put_job() {
  local name="$1" body="$2" attempt refused_host
  for attempt in 1 2 3 4 5; do
    JOB_PROV="Failed" JOB_ATTEMPTS="$attempt"
    if JOB_ERROR="$(printf '%s' "$body" | az rest --method PUT \
      --uri "${ARM}/subscriptions/${SUB_ID}/resourceGroups/${RG}/providers/Microsoft.App/jobs/${name}?api-version=2024-03-01" \
      --headers "Content-Type=application/json" --body @/dev/stdin -o none 2>&1)"; then
      JOB_ERROR=""
      for _ in $(seq 1 20); do
        JOB_PROV="$(az containerapp job show -g "$RG" -n "$name" --query properties.provisioningState -o tsv 2>/dev/null || echo InProgress)"
        [[ "$JOB_PROV" == "Succeeded" || "$JOB_PROV" == "Failed" || "$JOB_PROV" == "Canceled" ]] && break
        sleep 3
      done
      [[ "$JOB_PROV" == "Failed" ]] || break
    # Azure can still be deleting the identity of an earlier job with this name.
    elif [[ "$JOB_ERROR" != *"pending delete operation"* ]] && ! fdai_az_error_is_transient "$JOB_ERROR"; then
      break
    fi
    # Azure waits minutes before it reports this timeout. Once more finds a short cut; a closed firewall stays closed.
    [[ "$attempt" -lt 5 && ( "$attempt" -lt 2 || "$JOB_ERROR" != *WebhookValidationTimeout* ) ]] || break
    if refused_host="$(refused_pull_host "$JOB_ERROR")"; then
      refused_host="the firewall ${MC_NET_HOP} may block ${refused_host}, or the private registry address may still be spreading"
    elif [[ "$JOB_ERROR" == *"pending delete operation"* ]]; then
      refused_host="it still deletes the earlier job with this name"
    else
      refused_host="the private registry address may still be spreading"
    fi
    echo "[update-console-azure] Azure did not accept '${name}' yet (attempt ${attempt}/5; ${refused_host}) - sending it again..." >&2
    sleep "${FDAI_ACA_RETRY_DELAY:-15}"
  done
}

run_aca_migration_job() {
  local mig_img="$1" mode="$2"
  local db_url
  if ! db_url="$(read_db_url)" || [[ -z "$db_url" ]]; then
    echo "ERROR: could not read 'fdai-database-url' secret from '${APP_NAMES[core-control-plane]:-${APP_NAMES[operator-service]:-${APP_NAMES[console-v1]:-?}}}'; aborting before workload rollout (pass --skip-migrations only if schema is already compatible)." >&2
    exit 1
  fi
  local job_name="caj-fdai-update-migrate"
  echo "[update-console-azure] Running ACA DB $(database_job_word "$mode") job '${job_name}' (${mig_img})..."
  local _jrc=0 running
  az_read containerapp job show -g "$RG" -n "$job_name" --query id -o tsv </dev/null >/dev/null || _jrc=$?
  if [[ "$_jrc" -eq 0 ]]; then
    running="$(az containerapp job execution list -g "$RG" -n "$job_name" --query "[?properties.status=='Running' || properties.status=='Processing'].name" -o tsv 2>/dev/null || echo unknown)"
    if [[ -n "$running" ]]; then
      echo "ERROR: a previous migration execution of '${job_name}' is still running (${running//$'\n'/,}); refusing to delete it. Wait for it to finish and retry." >&2
      exit 1
    fi
    az containerapp job delete -g "$RG" -n "$job_name" --yes >/dev/null
    for _ in $(seq 1 15); do
      az containerapp job show -g "$RG" -n "$job_name" --query id -o tsv </dev/null >/dev/null 2>&1 || break
      sleep 3
    done
  elif [[ "$_jrc" -ne 3 ]]; then
    echo "ERROR: could not inspect existing migration job '${job_name}'." >&2
    exit 1
  fi

  local reg_cfg='[]'
  local id_cfg='{"type":"None"}'
  if [[ "$USE_DIRECT_PULL" -eq 0 && -n "$ACA_UAMI_MIGRATE" ]]; then
    reg_cfg="$(jq -cn --arg s "$TARGET_ACR_LOGIN" --arg i "$ACA_UAMI_MIGRATE" '[{server:$s, identity:$i}]')"
    id_cfg="$(jq -cn --arg i "$ACA_UAMI_MIGRATE" '{type:"UserAssigned", userAssignedIdentities:{($i):{}}}')"
  fi

  # The database URL of a self-hosted PostgreSQL names a CA file, so the job needs that file too.
  local pg_ca=""
  if [[ "$db_url" == *"sslrootcert=${FDAI_PG_CA_DIR}/"* ]]; then
    pg_ca="$(az_read containerapp secret show -g "$RG" -n "${APP_NAMES[core-control-plane]:-${APP_NAMES[operator-service]:-${APP_NAMES[console-v1]:-}}}" \
      --secret-name "$FDAI_PG_CA_NAME" -o json | jq -r '.value // empty')" || pg_ca=""
    if [[ -z "$pg_ca" ]]; then
      echo "ERROR: could not read the CA certificate of the database ('${FDAI_PG_CA_NAME}'); aborting before workload rollout. Run deploy-console-azure.sh again to restore it." >&2
      exit 1
    fi
  fi

  local mig_cmd
  mig_cmd="set -eu; $(fdai_ledger_migrator_cmd)"

  local job_loc="${ACA_REGION:-$RG_LOCATION}"
  # The DB URL reaches jq via stdin (--rawfile /dev/stdin) and ARM via stdin: never argv or a temp file.
  local job_body
  job_body="$(printf '%s' "$db_url" | jq -n \
    --arg loc "$job_loc" \
    --arg envId "$ACA_ENV_ID" \
    --arg img "$mig_img" \
    --arg cmd "$mig_cmd" \
    --rawfile dbUrl /dev/stdin \
    --arg source "${RETURN_SOURCE_HOST:-}" \
    --argjson guard "$(database_job_env "$mode")" \
    --argjson secs "$FDAI_DB_JOB_SECS" \
    --argjson regs "$reg_cfg" \
    --argjson ident "$id_cfg" \
    '{
      location: $loc,
      identity: $ident,
      properties: {
        environmentId: $envId,
        configuration: {
          triggerType: "Manual",
          replicaTimeout: $secs,
          replicaRetryLimit: 0,
          registries: $regs,
          secrets: ([{ name: "fdai-database-url", value: $dbUrl }]
            + (if $source != "" then [{ name: "fdai-return-source-url", value: ($dbUrl | sub("@[^/:?]+"; "@" + $source)) }] else [] end)),
          manualTriggerConfig: { replicaCompletionCount: 1, parallelism: 1 }
        },
        template: {
          containers: [{
            name: "pg-migrator",
            image: $img,
            command: ["/bin/sh", "-c", $cmd],
            resources: { cpu: 0.5, memory: "1Gi" },
            env: ([{ name: "FDAI_DATABASE_URL", secretRef: "fdai-database-url" }]
              + (if $source != "" then [{ name: "FDAI_RETURN_SOURCE_URL", secretRef: "fdai-return-source-url" }] else [] end) + $guard)
          }]
        }
      }
    }' | fdai_pg_tls_aca_mount "$pg_ca")"
  unset db_url

  aca_put_job "$job_name" "$job_body"
  unset job_body
  print_refused_pull "$JOB_ERROR"
  [[ -z "$JOB_ERROR" ]] || printf '%s\n' "${JOB_ERROR:0:900}" >&2
  if [[ "$JOB_PROV" != "Succeeded" ]]; then
    echo "ERROR: ACA DB migration job '${job_name}' failed provisioning (state=${JOB_PROV}). Aborting before workload rollout." >&2
    az containerapp job delete -g "$RG" -n "$job_name" --yes >/dev/null 2>&1 \
      || echo "[update-console-azure] WARN: could not delete un-started migration job '${job_name}'." >&2
    exit 1
  fi

  local exec_name status
  [[ "$mode" != check && "$mode" != restore-drill ]] || DB_CHECK_JOB_DELETE=(az containerapp job delete -g "$RG" -n "$job_name" --yes)
  _DB_PROGRESS_AT=$SECONDS
  FDAI_ACA_POLL_HOOK=aca_database_progress FDAI_ACA_POLL_DELAY="${FDAI_MIGRATION_POLL_INTERVAL:-5}" \
    run_aca_job_execution "$job_name" "${FDAI_MIGRATION_POLLS:-$((FDAI_DB_JOB_SECS / 5))}" || {
    echo "ERROR: could not start the ACA DB migration job '${job_name}'. Aborting before workload rollout." >&2
    exit 1
  }
  exec_name="$ACA_JOB_EXEC"
  status="$ACA_JOB_STATUS"
  if [[ "$status" == "Succeeded" ]]; then
    # The result of a finished update is only information, so a slow log does not hold it up.
    fdai_db_aca_log "$job_name" "$exec_name" "$([[ "$mode" == update ]] && echo 2 || echo 18)" pg-migrator "$(database_job_mark "$mode")"
    finish_database_job "$mode" 1 az containerapp job delete -g "$RG" -n "$job_name" --yes
    az containerapp job delete -g "$RG" -n "$job_name" --yes >/dev/null 2>&1 \
      || echo "[update-console-azure] WARN: could not delete completed migration job '${job_name}'." >&2
    echo "[update-console-azure] ACA DB $(database_job_word "$mode") job succeeded (${exec_name})."
    return 0
  fi
  if [[ "$status" != "Failed" && "$status" != "Stopped" && "$status" != "Degraded" ]]; then
    echo "ERROR: ACA DB migration execution '${exec_name}' is still ${status:-running} after the timeout; it was NOT stopped or deleted (deleting it mid-migration could corrupt the schema)." >&2
    echo "       Monitor: az containerapp job execution show -g ${RG} -n ${job_name} --job-execution-name ${exec_name}" >&2
    echo "ERROR: Aborting before workload rollout." >&2
    exit 1
  fi
  # A job that somebody stopped never prints its result, so only its last lines are worth a short wait.
  fdai_db_aca_log "$job_name" "$exec_name" "$([[ "$status" == Stopped ]] && echo 4 || echo 18)" pg-migrator "$(database_job_mark "$mode")"
  if [[ "$status" == Stopped && "$mode" == update && "$DB_LOG" != *FDAI_DATABASE_JSON=* ]]; then
    DB_LOG+=$'\nFDAI_DATABASE_JSON={"mode":"update","result":"failed","reason":"stopped"}'
  fi
  finish_database_job "$mode" 0 az containerapp job delete -g "$RG" -n "$job_name" --yes
  if [[ -n "$DB_LOG" ]]; then
    echo "[update-console-azure] Last lines of the database job:" >&2
    grep -vE 'FDAI_DATABASE_JSON=|FDAI_RETURN_JSON=|FDAI_DB_PROGRESS=' <<<"$DB_LOG" | tail -n 20 | cut -c1-500 >&2 || true
  else
    echo "[update-console-azure] WARN: Azure did not return the log of the database job." >&2
  fi
  echo "ERROR: ACA DB migration job failed (execution=${exec_name}, status=${status}). Execution summary:" >&2
  az containerapp job execution show -g "$RG" -n "$job_name" --job-execution-name "$exec_name" -o json >&2 2>/dev/null \
    || echo "[update-console-azure] WARN: could not read execution summary." >&2
  echo "ERROR: Aborting before workload rollout (job '${job_name}' kept for inspection)." >&2
  exit 1
}

# An installation from before Key Vault keeps working; the installer moves its secrets on the next run.
print_key_vault_note() {
  local uses=1
  if [[ "$RUNTIME" == "aca" ]]; then
    jq -e 'any(.[]?; any(.properties.configuration.secrets[]?; .name == "fdai-database-url" and (.keyVaultUrl // "") == ""))' \
      <<<"${ACA_APPS_JSON:-[]}" >/dev/null 2>&1 && uses=0
  else
    [[ "$(aks_db_secret_name)" == "fdai-db-secret" ]] && uses=0 # fdai-ignore: fdai-ql/shell-auth-weak-eq reason=compares the name of a Kubernetes Secret, not a credential
  fi
  [[ "$uses" -eq 1 ]] && return 0
  echo "[update-console-azure] NOTE: this installation keeps its application secrets outside Azure Key Vault. Run deploy-console-azure.sh again with the same options to move them to a Key Vault."
}

# aca_database_progress <job> <execution>: about once a minute, what the running job reached.
_DB_PROGRESS_AT=0
aca_database_progress() {
  (( SECONDS - _DB_PROGRESS_AT >= ${FDAI_DB_PROGRESS_SECS:-60} )) || return 0
  _DB_PROGRESS_AT=$SECONDS
  fdai_db_progress "$(az containerapp job logs show -g "$RG" -n "$1" --execution "$2" --container pg-migrator --tail 20 --format text </dev/null 2>/dev/null || true)"
  echo "[update-console-azure] The database job is still running."
}

run_aks_migration_job() {
  local mig_img="$1" mode="$2" guard_env
  guard_env="$(database_job_env "$mode" | jq -r '.[] | "            - { name: \(.name), value: \"\(.value)\" }"')"
  local job="fdai-update-migrate" job_json active
  echo "[update-console-azure] Running AKS DB $(database_job_word "$mode") job '${job}' (${mig_img})..."
  job_json="$(kubectl -n "$K8S_NAMESPACE" get job "$job" -o json 2>/dev/null || true)"
  if [[ -n "${job_json// /}" ]]; then
    active="$(jq -r '.status.active // 0' <<<"$job_json" 2>/dev/null || echo 0)"
    if [[ "$active" != "0" ]]; then
      echo "ERROR: a previous migration Job '${job}' is still running (active=${active}); refusing to delete it. Wait for it to finish and retry." >&2
      exit 1
    fi
    kubectl -n "$K8S_NAMESPACE" delete job "$job" --ignore-not-found >/dev/null
  fi
  # JSON string literal == valid YAML flow scalar.
  local AKS_MIG_CMD_JSON
  AKS_MIG_CMD_JSON="$(jq -cn --arg c "set -eu; $(fdai_ledger_migrator_cmd)" '$c')"
  local db_secret pg_ca pg_ca_mount="" pg_ca_volume="" source_env=""
  db_secret="$(aks_db_secret_name)"
  if [[ -n "${RETURN_SOURCE_HOST:-}" ]]; then
    # The address of the restored server holds the password, so it reaches the cluster on stdin and is deleted afterwards.
    read_db_url | jq -R --arg h "$RETURN_SOURCE_HOST" --arg n "$RETURN_SOURCE_SECRET" '
      {apiVersion: "v1", kind: "Secret", metadata: {name: $n}, stringData: {url: sub("@[^/:?]+"; "@" + $h)}}' \
      | kubectl -n "$K8S_NAMESPACE" apply -f - >/dev/null
    source_env="            - { name: FDAI_RETURN_SOURCE_URL, valueFrom: { secretKeyRef: { name: ${RETURN_SOURCE_SECRET}, key: url } } }"
  fi
  if ! pg_ca="$(fdai_pg_tls_aks_ca "$K8S_NAMESPACE")"; then
    echo "ERROR: could not read ConfigMap '${FDAI_PG_CA_NAME}'; aborting before workload rollout." >&2
    exit 1
  fi
  # The database URL of a self-hosted PostgreSQL names a CA file, so the job needs that file too.
  if [[ -n "$pg_ca" ]]; then
    pg_ca_mount="          volumeMounts: [{ name: ${FDAI_PG_CA_NAME}, mountPath: ${FDAI_PG_CA_DIR}, readOnly: true }]"
    pg_ca_volume="      volumes: [{ name: ${FDAI_PG_CA_NAME}, configMap: { name: ${FDAI_PG_CA_NAME} } }]"
  fi
  kubectl -n "$K8S_NAMESPACE" apply -f - >/dev/null <<EOF
apiVersion: batch/v1
kind: Job
metadata:
  name: ${job}
  labels:
    app: fdai-pg-migrator
spec:
  backoffLimit: 0
  ttlSecondsAfterFinished: 86400
  template:
    metadata:
      labels:
        app: fdai-pg-migrator
    spec:
      restartPolicy: Never
      securityContext:
        runAsNonRoot: true
        runAsUser: 999
        runAsGroup: 999
        seccompProfile:
          type: RuntimeDefault
      containers:
        - name: pg-migrator
          image: ${mig_img}
          command:
            - /bin/sh
            - -c
            - ${AKS_MIG_CMD_JSON}
          securityContext:
            allowPrivilegeEscalation: false
            capabilities:
              drop:
                - ALL
          env:
            - name: FDAI_DATABASE_URL
              valueFrom:
                secretKeyRef:
                  name: ${db_secret}
                  key: FDAI_DATABASE_URL
${guard_env}
${source_env}
${pg_ca_mount}
${pg_ca_volume}
EOF
  _DB_PROGRESS_AT=$SECONDS
  [[ "$mode" != check && "$mode" != restore-drill ]] || DB_CHECK_JOB_DELETE=(kubectl -n "$K8S_NAMESPACE" delete job "$job" --ignore-not-found --wait=false)
  local deadline=$(( SECONDS + FDAI_DB_JOB_SECS )) succeeded=0 failed=0
  active=1
  while (( SECONDS < deadline )); do
    job_json="$(kubectl -n "$K8S_NAMESPACE" get job "$job" -o json 2>/dev/null || true)"
    [[ -n "${job_json// /}" ]] || job_json='{}'
    succeeded="$(jq -r '.status.succeeded // 0' <<<"$job_json" 2>/dev/null || echo 0)"
    failed="$(jq -r '.status.failed // 0' <<<"$job_json" 2>/dev/null || echo 0)"
    active="$(jq -r '.status.active // 0' <<<"$job_json" 2>/dev/null || echo 0)"
    [[ "$succeeded" != "0" || "$failed" != "0" ]] && break
    if (( SECONDS - _DB_PROGRESS_AT >= ${FDAI_DB_PROGRESS_SECS:-60} )); then
      _DB_PROGRESS_AT=$SECONDS
      fdai_db_progress "$(kubectl -n "$K8S_NAMESPACE" logs "job/${job}" --tail=20 2>/dev/null || true)"
      echo "[update-console-azure] The database job is still running."
    fi
    sleep "${FDAI_MIGRATION_POLL_INTERVAL:-5}"
  done
  DB_LOG="$(kubectl -n "$K8S_NAMESPACE" logs "job/${job}" --tail=100 2>/dev/null || true)"
  if [[ "$succeeded" != "0" ]]; then
    finish_database_job "$mode" 1 kubectl -n "$K8S_NAMESPACE" delete job "$job" --ignore-not-found
    kubectl -n "$K8S_NAMESPACE" delete job "$job" --ignore-not-found >/dev/null 2>&1 \
      || echo "[update-console-azure] WARN: could not delete completed migration job '${job}'." >&2
    echo "[update-console-azure] AKS DB $(database_job_word "$mode") job succeeded."
    return 0
  fi
  if [[ "$failed" == "0" ]]; then
    echo "ERROR: AKS DB migration Job '${job}' is still running after the timeout (active=${active}); it was NOT deleted (deleting it mid-migration could corrupt the schema)." >&2
    echo "       Monitor: kubectl -n ${K8S_NAMESPACE} logs -f job/${job}" >&2
    echo "ERROR: Aborting before workload rollout." >&2
    exit 1
  fi
  finish_database_job "$mode" 0 kubectl -n "$K8S_NAMESPACE" delete job "$job" --ignore-not-found
  echo "ERROR: AKS DB migration job failed. Aborting before workload rollout (job '${job}' kept for inspection)." >&2
  if [[ -n "$DB_LOG" ]]; then
    grep -vE 'FDAI_DATABASE_JSON=|FDAI_RETURN_JSON=|FDAI_DB_PROGRESS=' <<<"$DB_LOG" | tail -n 20 | cut -c1-500 >&2 || true
  else
    echo "[update-console-azure] WARN: could not read migration job logs." >&2
  fi
  exit 1
}

