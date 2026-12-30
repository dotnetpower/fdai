# shellcheck shell=bash
# Read-only observation access for FDAI Core, shared by the installer and the updater.
#
# Source after lib/az-common.sh:
#   source "$(dirname "${BASH_SOURCE[0]}")/lib/observer-access.sh"
#
# What it does, using the operator's own `az` login (never a console user's token):
#   1. Lists the enabled subscriptions the operator can see in the installation tenant.
#   2. Creates the missing Azure Resource Graph reader identities
#      (`id-fdai-arg-reader-00..19`, one per subscription, at most 20). Each identity has its own
#      Resource Graph request quota; more identities than subscriptions would stay idle.
#   3. Grants read-only roles at the management group, so later subscriptions are included.
#      Without rights there, it grants them on each subscription instead.
#   4. Reports subscriptions it could not grant, with the command an administrator can run.
#
# It never grants a role that can change resources, never deletes an identity or an assignment, and
# can be repeated safely.
#
# `fdai_oa_grant_targets` is the narrow variant: it grants only on the subscriptions and resource groups
# that the operator selected, and creates no identity.
#
# Inputs : OA_RG OA_SUB_ID OA_TENANT_ID OA_REGION OA_CORE_PRINCIPAL, optional OA_MANAGEMENT_GROUP
#          (default: tenant root), OA_TAG_ARGS (array), OA_LOG (log prefix), OA_READER_GROUP.
#
# OA_READER_GROUP: how the reader identities get the Reader role.
#   ""            what this installation used before, else "individual"
#   individual    each reader identity has its own assignment (default)
#   create        a new Entra security group holds the reader identities, and the group has the assignment
#   <object id>   the same with an existing security group that is made for this purpose
# The group is only for the reader identities, and FDAI gives it only the Reader role. Core keeps its own assignments,
# so the regular collection works at once. A group membership can take several hours until Azure applies it; until
# then only the fast change detection of the reader identities is missing. Without the right to use a group,
# the assignments are individual. Assignments that already exist are never removed.
# Outputs: OA_STATE (ready|pending|unknown), OA_PLAN (array), OA_MODE, OA_POOL_IDS,
#          OA_POOL_CLIENT_IDS, OA_POOL_NAMES (arrays), OA_SUBS_TOTAL, OA_UNCOVERED_JSON, OA_CORE_ENV,
#          OA_GROUP_ID (empty without a group), OA_GROUP_MISSING (reader principals that are not members yet).

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

if [[ -n "${_FDAI_OBSERVER_ACCESS_LOADED:-}" ]]; then
  return 0
fi
_FDAI_OBSERVER_ACCESS_LOADED=1

OA_MAX_POOL=20
OA_PARALLEL=8
OA_GROUP_TAG="fdai_reader_group"
OA_ROLE_READER="acdd72a7-3385-48ef-bd42-f606fba81ae7"
# Core only: cost, metrics, Defender and log queries. All four are read-only built-in roles.
OA_CORE_EXTRA_ROLES=(
  "72fafb9e-0641-4937-9268-a91bfd8191a3|Cost Management Reader"
  "43d0d8ad-25c7-4714-9337-8ba259a9fe05|Monitoring Reader"
  "39bc4728-0917-49c7-9d2c-d95423bc2eb4|Security Reader"
  "73c42c96-874c-492b-b04d-ab87d138a893|Log Analytics Reader"
)

_oa_log() { echo "[${OA_LOG:-observer-access}] $*"; }

_oa_reset() {
  OA_STATE="unknown"
  OA_MODE="none"
  OA_PLAN=()
  OA_POOL_IDS=()
  OA_POOL_CLIENT_IDS=()
  OA_POOL_PRINCIPALS=()
  OA_POOL_NAMES=()
  OA_POOL_MISSING=()
  OA_GROUP_ID=""
  OA_GROUP_CREATE=0
  OA_GROUP_MEMBERS=""
  OA_GROUP_MISSING=()
  OA_SUBS_JSON='[]'
  OA_IN_BOUNDARY_JSON='[]'
  OA_UNCOVERED_JSON='[]'
  OA_SUBS_TOTAL=0
  OA_CORE_ENV=()
  declare -p OA_TAG_ARGS >/dev/null 2>&1 || OA_TAG_ARGS=()
  OA_MANAGEMENT_GROUP="${OA_MANAGEMENT_GROUP:-$OA_TENANT_ID}"
  OA_MG_SCOPE="/providers/Microsoft.Management/managementGroups/${OA_MANAGEMENT_GROUP}"
}

# Prints every `.value` row of a paginated ARM list as one JSON array; rc 1 when it cannot be read.
_oa_rows() {
  local url="$1" page rows='[]' n=0
  while [[ -n "$url" ]]; do
    n=$((n + 1))
    [[ "$n" -le 50 && "$url" == "${FDAI_ARM_ENDPOINT}/"* ]] || return 1
    page="$(FDAI_AZ_ERR_FILE=/dev/null az_retry rest --method GET --url "$url" -o json)" || return 1
    jq -e '.value | type == "array"' <<<"$page" >/dev/null 2>&1 || return 1
    rows="$(jq -c --slurpfile p <(printf '%s' "$page") '. + $p[0].value' <<<"$rows")" || return 1
    url="$(jq -r '.nextLink // empty' <<<"$page")"
  done
  printf '%s' "$rows"
}

# `az rest` uses the default account's tenant for URLs without a subscription id.
_oa_default_tenant_matches() {
  local t
  t="$(command az account show --query tenantId -o tsv 2>/dev/null || true)"
  [[ -n "$t" && "${t,,}" == "${OA_TENANT_ID,,}" ]]
}

_oa_load_subscriptions() {
  local rows='[]' filter
  filter='[.[] | select((.tenantId // "" | ascii_downcase) == ($t | ascii_downcase)) | select(.state == "Enabled")
           | {id: ((.subscriptionId // .id) | ascii_downcase), name: (.displayName // .name // "")}]
          | unique_by(.id)'
  if _oa_default_tenant_matches; then
    rows="$(_oa_rows "${FDAI_ARM_ENDPOINT}/subscriptions?api-version=2022-12-01")" || rows='[]'
  fi
  OA_SUBS_JSON="$(jq -c --arg t "$OA_TENANT_ID" "$filter" <<<"$rows" 2>/dev/null || echo '[]')"
  if [[ "$OA_SUBS_JSON" == "[]" ]]; then
    rows="$(command az account list -o json 2>/dev/null || echo '[]')"
    OA_SUBS_JSON="$(jq -c --arg t "$OA_TENANT_ID" "$filter" <<<"$rows" 2>/dev/null || echo '[]')"
  fi
  OA_SUBS_TOTAL="$(jq -r 'length' <<<"${OA_SUBS_JSON:-[]}" 2>/dev/null || echo 0)"
  [[ "$OA_SUBS_TOTAL" =~ ^[0-9]+$ && "$OA_SUBS_TOTAL" -gt 0 ]]
}

# Subscriptions FDAI may be granted on. The tenant root covers all of them. A narrower management
# group is a boundary the operator chose: nothing outside it is granted, not even as a fallback.
_oa_load_boundary() {
  if [[ "${OA_MANAGEMENT_GROUP,,}" == "${OA_TENANT_ID,,}" ]]; then
    OA_IN_BOUNDARY_JSON="$OA_SUBS_JSON"
    return 0
  fi
  local rows='[]'
  if _oa_default_tenant_matches; then
    rows="$(_oa_rows "${FDAI_ARM_ENDPOINT}${OA_MG_SCOPE}/descendants?api-version=2020-05-01")" || rows='[]'
  fi
  OA_IN_BOUNDARY_JSON="$(jq -c --slurpfile d <(printf '%s' "$rows") --arg own "${OA_SUB_ID,,}" '
    ([$d[0][] | select((.type // "") | test("subscriptions$"; "i")) | .name | ascii_downcase] + [$own]) as $in
    | map(select(.id as $i | $in | index($i)))' <<<"$OA_SUBS_JSON")"
}

_oa_load_pool() {
  local rows
  rows="$(az_retry identity list -g "$OA_RG" -o json 2>/dev/null)" || return 1
  rows="$(jq -c --argjson max "$OA_MAX_POOL" '
    [.[] | select(.name | test("-arg-reader-[0-9]{2}$"))] | sort_by(.name[-2:]) | unique_by(.name[-2:]) | .[:$max]' \
    <<<"${rows:-[]}")" || return 1
  mapfile -t OA_POOL_NAMES < <(jq -r '.[].name' <<<"$rows")
  mapfile -t OA_POOL_IDS < <(jq -r '.[].id' <<<"$rows")
  mapfile -t OA_POOL_CLIENT_IDS < <(jq -r '.[].clientId' <<<"$rows")
  mapfile -t OA_POOL_PRINCIPALS < <(jq -r '.[].principalId' <<<"$rows")
  OA_POOL_MISSING=()
  local want i nn
  want="$(jq -r 'length' <<<"$OA_IN_BOUNDARY_JSON")"
  if (( want > OA_MAX_POOL )); then want="$OA_MAX_POOL"; fi
  for (( i = 0; i < OA_MAX_POOL && ${#OA_POOL_NAMES[@]} + ${#OA_POOL_MISSING[@]} < want; i++ )); do
    nn="$(printf '%02d' "$i")"
    [[ " ${OA_POOL_NAMES[*]} " == *"-arg-reader-${nn} "* ]] || OA_POOL_MISSING+=("id-fdai-arg-reader-${nn}")
  done
}

_oa_assignments_at() {
  _oa_rows "${FDAI_ARM_ENDPOINT}$1/providers/Microsoft.Authorization/roleAssignments?api-version=2022-04-01&\$filter=atScope()"
}

# _oa_has <assignment rows> <principal> <role guid>
_oa_has() {
  jq -e --arg p "${2,,}" --arg r "$3" 'any(.[]; .properties
    | (.principalId // "" | ascii_downcase) == $p and (.roleDefinitionId // "" | ascii_downcase | endswith("/" + $r)))' \
    <<<"$1" >/dev/null 2>&1
}

_oa_all_readers_present() {
  local rows="$1" p group=0
  _oa_has "$rows" "$OA_CORE_PRINCIPAL" "$OA_ROLE_READER" || return 1
  if [[ -n "$OA_GROUP_ID" ]]; then
    # Members are checked on their own, because they are the same for every scope.
    _oa_has "$rows" "$OA_GROUP_ID" "$OA_ROLE_READER" && group=1
  fi
  for p in "${OA_POOL_PRINCIPALS[@]}"; do
    [[ "$group" == "1" ]] || _oa_has "$rows" "$p" "$OA_ROLE_READER" || return 1
  done
}

_oa_group_url() { printf '%s/v1.0/groups' "${FDAI_GRAPH_ENDPOINT:-https://graph.microsoft.com}"; }

# Selects the group from OA_READER_GROUP or from the tag that an earlier run left. Read-only.
_oa_load_group() {
  local want="${OA_READER_GROUP:-}" info
  if [[ -z "$want" ]]; then
    want="$(command az group show -n "$OA_RG" --subscription "$OA_SUB_ID" --query "tags.${OA_GROUP_TAG}" -o tsv 2>/dev/null || true)"
  fi
  case "${want,,}" in
    ""|none|null|individual) return 0 ;;
    create) OA_GROUP_CREATE=1; return 0 ;;
  esac
  fdai_is_guid "$want" || { _oa_log "WARN: the reader group '${want}' is not an object ID; the reader identities keep individual assignments." >&2; return 0; }
  # The object ID is enough for a role assignment, so an account that cannot read the directory can still use it.
  if _oa_default_tenant_matches \
    && info="$(FDAI_AZ_ERR_FILE=/dev/null az_retry rest --method GET --url "$(_oa_group_url)/${want}?\$select=id,securityEnabled,groupTypes" -o json 2>/dev/null)" \
    && ! jq -e '.securityEnabled == true and ((.groupTypes // []) | index("DynamicMembership") | not)' <<<"$info" >/dev/null 2>&1; then
    _oa_log "WARN: group ${want} is not a security group with assigned members; the reader identities keep individual assignments." >&2
    return 0
  fi
  OA_GROUP_ID="${want,,}"
  _oa_load_group_members
}

_oa_load_group_members() {
  local url rows p
  OA_GROUP_MISSING=()
  # Graph lists service principals only in this typed form.
  url="$(_oa_group_url)/${OA_GROUP_ID}/members/microsoft.graph.servicePrincipal?\$select=id&\$top=999"
  rows="$(FDAI_AZ_ERR_FILE=/dev/null az_retry rest --method GET --url "$url" -o json 2>/dev/null)" || rows='{}'
  OA_GROUP_MEMBERS=" $(jq -r '[.value[]?.id | ascii_downcase] | join(" ")' <<<"$rows" 2>/dev/null || true) "
  for p in "${OA_POOL_PRINCIPALS[@]}"; do
    [[ "$OA_GROUP_MEMBERS" == *" ${p,,} "* ]] || OA_GROUP_MISSING+=("$p")
  done
}

_oa_remember_group() {
  command az tag update --resource-id "/subscriptions/${OA_SUB_ID}/resourceGroups/${OA_RG}" --operation Merge \
    --tags "${OA_GROUP_TAG}=$1" -o none >/dev/null 2>&1 \
    || _oa_log "WARN: the choice of the reader group could not be saved on ${OA_RG}. Pass --reader-group again on the next run." >&2
}

# Creates the group if asked, and adds the missing members. Never fails: without a group the assignments are
# individual, and members that could not be added stay in OA_GROUP_MISSING.
_oa_apply_group() {
  local body id p err errf left=() attempt
  if [[ "${OA_READER_GROUP:-}" == "individual" ]]; then _oa_remember_group none; return 0; fi
  if [[ "$OA_GROUP_CREATE" == "1" ]]; then
    body="$(jq -cn --arg n "fdai-readers-${OA_RG}" --arg k "fdai-readers-$(printf '%s' "$OA_SUB_ID/$OA_RG" | fdai_sha256 | cut -c1-12)" \
      '{displayName: $n[:120], description: "FDAI identities that only read Azure. Members get the Reader role.", mailEnabled: false, mailNickname: $k, securityEnabled: true}')"
    id="$(_oa_default_tenant_matches && FDAI_AZ_ERR_FILE=/dev/null az_retry rest --method POST --url "$(_oa_group_url)" \
      --headers Content-Type=application/json --body "$body" --query id -o tsv 2>/dev/null || true)"
    if ! fdai_is_guid "$id"; then
      _oa_log "NOTE: this account cannot create an Entra group, so each reader identity gets its own assignment. To use a group later, an Entra administrator creates one, and the next run gets --reader-group <object ID>." >&2
      OA_GROUP_CREATE=0
      return 0
    fi
    OA_GROUP_CREATE=0
    OA_GROUP_ID="${id,,}"
    _oa_log "Created the Entra group fdai-readers-${OA_RG} (${OA_GROUP_ID}) for the reader identities."
    OA_GROUP_MISSING=("${OA_POOL_PRINCIPALS[@]}")
  elif [[ -n "$OA_GROUP_ID" ]]; then
    _oa_load_group_members
  else
    return 0
  fi
  _oa_remember_group "$OA_GROUP_ID"
  errf="$(mktemp "${TMPDIR:-/tmp}/.fdai-oa-err-XXXXXX")"
  for p in "${OA_GROUP_MISSING[@]}"; do
    err=""
    for attempt in 1 2 3 4 5 6; do
      if FDAI_AZ_ERR_FILE="$errf" az_retry rest --method POST --url "$(_oa_group_url)/${OA_GROUP_ID}/members/\$ref" \
        --headers Content-Type=application/json \
        --body "{\"@odata.id\":\"${FDAI_GRAPH_ENDPOINT:-https://graph.microsoft.com}/v1.0/directoryObjects/${p}\"}" -o none >/dev/null; then
        continue 2
      fi
      err="$(cat "$errf" 2>/dev/null || true)"
      if grep -qi "already exist" <<<"$err"; then continue 2; fi
      # A new identity or group takes a moment to reach every Entra ID replica.
      grep -qiE "ResourceNotFound|does not exist" <<<"$err" || break
      [[ "$attempt" -eq 6 ]] || sleep "${FDAI_OA_RETRY_DELAY:-10}"
    done
    left+=("$p")
  done
  rm -f "$errf"
  OA_GROUP_MISSING=("${left[@]}")
  if [[ "${#left[@]}" -gt 0 ]]; then
    {
      _oa_log "NOTE: ${#left[@]} reader identity(ies) could not be added to the group. The owner of the group or a Groups Administrator can run:"
      echo "  for p in ${left[*]}; do az ad group member add --group \"${OA_GROUP_ID}\" --member-id \"\$p\"; done"
    } >&2
  else
    _oa_log "NOTE: Azure can take several hours to apply a group membership. Until then FDAI reads Azure with the identity of Core."
  fi
}

# _oa_grant <scope> <principal> <role guid> [principal type]: rc 0 granted or already there, 2 not permitted, 1 failed.
_oa_grant() {
  local scope="$1" principal="$2" role="$3" hash name body errf err rc attempt
  hash="$(printf '%s' "${scope,,}|${principal,,}|${role}" | fdai_sha256)"
  name="${hash:0:8}-${hash:8:4}-${hash:12:4}-${hash:16:4}-${hash:20:12}"
  body="$(jq -cn --arg p "$principal" --arg r "/providers/Microsoft.Authorization/roleDefinitions/${role}" \
    --arg t "${4:-ServicePrincipal}" '{properties: {principalId: $p, principalType: $t, roleDefinitionId: $r}}')"
  errf="$(mktemp "${TMPDIR:-/tmp}/.fdai-oa-err-XXXXXX")"
  for attempt in 1 2 3 4 5 6; do
    rc=0
    FDAI_AZ_ERR_FILE="$errf" az_retry rest --method PUT \
      --url "${FDAI_ARM_ENDPOINT}${scope}/providers/Microsoft.Authorization/roleAssignments/${name}?api-version=2022-04-01" \
      --headers Content-Type=application/json --body "$body" -o none >/dev/null || rc=$?
    err="$(cat "$errf" 2>/dev/null || true)"
    if [[ "$rc" -eq 0 ]] || grep -q "RoleAssignmentExists" <<<"$err"; then
      rm -f "$errf"
      return 0
    fi
    # A new identity takes a moment to reach every Entra ID replica.
    grep -q "PrincipalNotFound" <<<"$err" || break
    [[ "$attempt" -eq 6 ]] || sleep "${FDAI_OA_RETRY_DELAY:-10}"
  done
  rm -f "$errf"
  if grep -qiE "AuthorizationFailed|does not have authorization|Forbidden" <<<"$err"; then
    return 2
  fi
  _oa_log "WARN: could not assign a read-only role at ${scope}: ${err%%$'\n'*}" >&2
  return 1
}

# Grants every missing role at one scope. The Reader role decides the result; the extra roles of
# Core only widen what it can show, so a failure there is reported and does not count.
# _oa_grant_scope <scope> [assignment rows]
_oa_grant_scope() {
  local scope="$1" rows="${2:-}" p entry rc readers=("${OA_POOL_PRINCIPALS[@]}")
  [[ -n "$rows" ]] || rows="$(_oa_assignments_at "$scope")" || rows='[]'
  if [[ -n "${OA_GROUP_ID:-}" && "${#readers[@]}" -gt 0 ]]; then readers=("$OA_GROUP_ID"); fi
  for p in "$OA_CORE_PRINCIPAL" "${readers[@]}"; do
    _oa_has "$rows" "$p" "$OA_ROLE_READER" && continue
    rc=0
    _oa_grant "$scope" "$p" "$OA_ROLE_READER" "$([[ "$p" == "${OA_GROUP_ID:-}" ]] && echo Group || echo ServicePrincipal)" || rc=$?
    [[ "$rc" -eq 0 ]] || return "$rc"
  done
  for entry in "${OA_CORE_EXTRA_ROLES[@]}"; do
    _oa_has "$rows" "$OA_CORE_PRINCIPAL" "${entry%%|*}" && continue
    _oa_grant "$scope" "$OA_CORE_PRINCIPAL" "${entry%%|*}" \
      || _oa_log "NOTE: optional role '${entry#*|}' was not assigned at ${scope}." >&2
  done
}

# _oa_each_subscription check|grant: prints the ids of subscriptions that stay without access.
_oa_each_subscription() {
  local action="$1" dir id n=0
  dir="$(mktemp -d "${TMPDIR:-/tmp}/.fdai-oa-XXXXXX")"
  while IFS= read -r id; do
    [[ -n "$id" ]] || continue
    (
      if [[ "$action" == "grant" ]]; then
        _oa_grant_scope "/subscriptions/${id}" || : > "${dir}/${id}"
      else
        rows="$(_oa_assignments_at "/subscriptions/${id}")" && _oa_all_readers_present "$rows" || : > "${dir}/${id}"
      fi
    ) &
    n=$((n + 1))
    if (( n % OA_PARALLEL == 0 )); then wait; fi
  done < <(jq -r '.[].id' <<<"$OA_IN_BOUNDARY_JSON")
  wait
  ls -1 "$dir"
  rm -rf "$dir"
}

# Everything outside the boundary plus the ids given on stdin.
_oa_set_uncovered() {
  local denied
  denied="$(jq -Rsc 'split("\n") | map(select(length > 0))')"
  OA_UNCOVERED_JSON="$(jq -c --argjson in "$OA_IN_BOUNDARY_JSON" --argjson denied "$denied" '
    ($in | map(.id)) as $ids
    | map(select((.id as $i | $ids | index($i) | not) or (.id as $i | $denied | index($i))))' <<<"$OA_SUBS_JSON")"
}

_oa_set_core_env() {
  local IFS=','
  OA_CORE_ENV=(
    "FDAI_OBSERVE_SCOPE=management-group"
    # Names let the console show these as "permission needed". Core drops each one once it can read it.
    "FDAI_PENDING_SUBSCRIPTIONS_B64=$(jq -c '.[:200]' <<<"$OA_UNCOVERED_JSON" | base64 | tr -d '\n' | tr '+/' '-_')"
  )
  if [[ "${#OA_POOL_CLIENT_IDS[@]}" -gt 0 ]]; then
    OA_CORE_ENV+=(
      "FDAI_ARG_HUB_SUBSCRIPTION_ID=${OA_SUB_ID}"
      "FDAI_ARG_UAMI_CLIENT_IDS=${OA_POOL_CLIENT_IDS[*]}"
      "FDAI_ARG_POLL_INTERVAL_SECS=${FDAI_ARG_POLL_INTERVAL_SECS:-60}"
    )
  fi
}

# Read-only. rc 1 means the current state could not be read; the caller must not treat it as ready.
fdai_oa_inspect() {
  _oa_reset
  _oa_load_subscriptions || return 1
  _oa_load_boundary
  _oa_load_pool || return 1
  _oa_load_group
  if [[ "$OA_GROUP_CREATE" == "1" ]]; then
    OA_PLAN+=("create an Entra group for the reader identities")
  elif [[ "${#OA_GROUP_MISSING[@]}" -gt 0 ]]; then
    OA_PLAN+=("add ${#OA_GROUP_MISSING[@]} reader identity(ies) to the group ${OA_GROUP_ID}")
  fi
  if [[ "${#OA_POOL_MISSING[@]}" -gt 0 ]]; then
    OA_PLAN+=("create ${#OA_POOL_MISSING[@]} Resource Graph reader identity(ies) in ${OA_RG}")
  fi
  local rows denied
  if _oa_default_tenant_matches && rows="$(_oa_assignments_at "$OA_MG_SCOPE")" && _oa_all_readers_present "$rows"; then
    OA_MODE="management-group"
    denied=""
  else
    denied="$(_oa_each_subscription check)"
    if [[ -z "$denied" ]]; then OA_MODE="subscription"; fi
  fi
  _oa_set_uncovered <<<"$denied"
  if [[ -n "$denied" || "${#OA_POOL_MISSING[@]}" -gt 0 ]]; then
    OA_PLAN+=("grant read-only roles at management group ${OA_MANAGEMENT_GROUP}, or on each of the $(jq -r length <<<"$OA_IN_BOUNDARY_JSON") subscription(s) if that is not permitted")
  fi
  if [[ "${#OA_PLAN[@]}" -gt 0 ]]; then OA_STATE="pending"; else OA_STATE="ready"; fi
  _oa_set_core_env
}

_oa_create_missing_identities() {
  # A subshell, so `wait` never waits for background jobs of the calling script.
  (
    n=0
    for name in "${OA_POOL_MISSING[@]}"; do
      az_retry identity create -g "$OA_RG" -n "$name" -l "$OA_REGION" "${OA_TAG_ARGS[@]}" -o none >/dev/null &
      n=$((n + 1))
      if (( n % OA_PARALLEL == 0 )); then wait; fi
    done
    wait
  )
  _oa_load_pool || return 1
  if [[ "${#OA_POOL_MISSING[@]}" -gt 0 ]]; then
    _oa_log "WARN: ${#OA_POOL_MISSING[@]} Resource Graph reader identity(ies) could not be created; continuing with ${#OA_POOL_NAMES[@]}." >&2
  fi
}

fdai_oa_print_admin_commands() {
  local scope principals="${OA_CORE_PRINCIPAL} ${OA_POOL_PRINCIPALS[*]}"
  [[ -z "${OA_GROUP_ID:-}" ]] || principals="$OA_CORE_PRINCIPAL"
  {
    _oa_log "An administrator with 'User Access Administrator' or 'Owner' can finish this with:"
    for scope in "$@"; do
      echo "  for p in ${principals}; do az role assignment create --assignee-object-id \"\$p\" --assignee-principal-type ServicePrincipal --role Reader --scope \"${scope}\"; done"
      [[ -z "${OA_GROUP_ID:-}" ]] || echo "  az role assignment create --assignee-object-id \"${OA_GROUP_ID}\" --assignee-principal-type Group --role Reader --scope \"${scope}\""
      echo "  for r in \"Cost Management Reader\" \"Monitoring Reader\" \"Security Reader\" \"Log Analytics Reader\"; do az role assignment create --assignee-object-id \"${OA_CORE_PRINCIPAL}\" --assignee-principal-type ServicePrincipal --role \"\$r\" --scope \"${scope}\"; done"
    done
  } >&2
}

# Creates what is missing. Missing permission is reported and is not an error (rc 0): FDAI keeps
# observing what it can read. rc 1 means the current state could not be read, so nothing was changed.
fdai_oa_apply() {
  fdai_oa_inspect || return 1
  if [[ "$OA_STATE" == "ready" ]]; then
    [[ -z "${OA_READER_GROUP:-}" ]] || _oa_remember_group "${OA_GROUP_ID:-none}"
    _oa_log "Observation access is up to date: ${OA_SUBS_TOTAL} subscription(s), ${#OA_POOL_NAMES[@]} reader identity(ies)."
    return 0
  fi
  if [[ "${#OA_POOL_MISSING[@]}" -gt 0 ]]; then
    _oa_log "Creating ${#OA_POOL_MISSING[@]} Resource Graph reader identity(ies)..."
    _oa_create_missing_identities || return 1
  fi
  _oa_apply_group
  local rc=0 denied="" left
  if _oa_default_tenant_matches; then
    _oa_log "Granting read-only roles at management group ${OA_MANAGEMENT_GROUP}..."
    _oa_grant_scope "$OA_MG_SCOPE" || rc=$?
  else
    rc=2
  fi
  if [[ "$rc" -eq 0 ]]; then
    OA_MODE="management-group"
  else
    _oa_log "Management group access was not granted; granting on each subscription instead."
    denied="$(_oa_each_subscription grant)"
    OA_MODE="subscription"
  fi
  _oa_set_uncovered <<<"$denied"
  _oa_set_core_env
  left="$(jq -r 'length' <<<"$OA_UNCOVERED_JSON")"
  _oa_log "Observation access: $((OA_SUBS_TOTAL - left)) of ${OA_SUBS_TOTAL} subscription(s) readable (${OA_MODE} scope), ${#OA_POOL_NAMES[@]} reader identity(ies)."
  if [[ "$OA_MODE" == "subscription" ]]; then
    _oa_log "NOTE: subscriptions created later are not included until access is granted at the management group." >&2
    fdai_oa_print_admin_commands "$OA_MG_SCOPE"
  fi
  if [[ "$left" -gt 0 ]]; then
    _oa_log "NOTE: ${left} subscription(s) still need permission; the console lists them as such." >&2
  fi
}

# Prints "denied <scope>" for each scope that stays without access, and "wider <scope>" for each Reader
# role that Core already holds above a selected scope.
_oa_each_target() {
  local dir scope n=0
  dir="$(mktemp -d "${TMPDIR:-/tmp}/.fdai-oa-XXXXXX")"
  for scope in "$@"; do
    (
      rows="$(_oa_assignments_at "$scope")" || rows='[]'
      jq -r --arg p "${OA_CORE_PRINCIPAL,,}" --arg r "$OA_ROLE_READER" --arg s "${scope,,}" '.[].properties
        | select((.principalId // "" | ascii_downcase) == $p and (.roleDefinitionId // "" | ascii_downcase | endswith("/" + $r)))
        | select((.scope // $s | ascii_downcase) != $s) | "wider \(.scope)"' <<<"$rows" > "${dir}/${n}.wider" || true
      # Only a role at the scope itself counts. An inherited one may be removed later.
      rows="$(jq -c --arg s "${scope,,}" 'map(select((.properties.scope // $s | ascii_downcase) == $s))' <<<"$rows")" || rows='[]'
      _oa_grant_scope "$scope" "$rows" || echo "denied ${scope}" > "${dir}/${n}.denied"
    ) &
    n=$((n + 1))
    if (( n % OA_PARALLEL == 0 )); then wait; fi
  done
  wait
  cat "$dir"/*.denied "$dir"/*.wider 2>/dev/null | sort -u || true
  rm -rf "$dir"
}

# fdai_oa_grant_targets <scope>... : read-only roles for Core on exactly these subscriptions and resource
# groups. Never fails: a scope without permission is reported with the command for an administrator.
# Needs OA_CORE_PRINCIPAL. Sets OA_DENIED (array of scopes).
fdai_oa_grant_targets() {
  local result wider=()
  OA_POOL_PRINCIPALS=()
  OA_GROUP_ID=""
  result="$(_oa_each_target "$@")"
  mapfile -t OA_DENIED < <(sed -n 's/^denied //p' <<<"$result")
  mapfile -t wider < <(sed -n 's/^wider //p' <<<"$result")
  _oa_log "Observation access: $(( $# - ${#OA_DENIED[@]} )) of $# selected scope(s) readable."
  if [[ "${#OA_DENIED[@]}" -gt 0 ]]; then
    _oa_log "NOTE: ${#OA_DENIED[@]} selected scope(s) still need permission." >&2
    fdai_oa_print_admin_commands "${OA_DENIED[@]}"
  fi
  if [[ "${#wider[@]}" -gt 0 ]]; then
    _oa_log "NOTE: Core still holds a wider Reader role from an earlier installation. This script never removes a role. To limit Core to the selection, an administrator can run:" >&2
    printf '  az role assignment delete --assignee "%s" --scope "%s"\n' $(for w in "${wider[@]}"; do printf '%s %s ' "$OA_CORE_PRINCIPAL" "$w"; done) >&2
  fi
}

# AKS only: lets the Core service account sign in as each reader identity.
fdai_oa_federate_pool() {
  local issuer="$1" subject="$2" cred_name="$3" name
  for name in "${OA_POOL_NAMES[@]}"; do
    if az identity federated-credential show -g "$OA_RG" --identity-name "$name" --name "$cred_name" -o none >/dev/null 2>&1; then
      continue
    fi
    az_retry identity federated-credential create -g "$OA_RG" --identity-name "$name" --name "$cred_name" \
      --issuer "$issuer" --subject "$subject" --audience "api://AzureADTokenExchange" -o none >/dev/null || return 1
  done
}

# Prints "<scope>|<management group>|<resource groups>|<targets>" of the Core app that is already
# installed, or nothing without one. Fails when Azure could not be read or the value is not known.
fdai_oa_installed_scope() { # rg core-app subscription
  local json
  if ! json="$(az containerapp list -g "$1" --subscription "$3" -o json --only-show-errors 2>&1)"; then
    [[ "$json" == *ResourceGroupNotFound* ]] && return 0
    return 1
  fi
  jq -er --arg app "$2" '
    ([.[] | select(.name == $app)][0].properties.template.containers[0].env // []
      | map(select((.name // "") | startswith("FDAI_OBSERVE_")) | {key: .name, value: (.value // "")}) | from_entries) as $env
    | ($env.FDAI_OBSERVE_SCOPE // "") as $scope
    | if $scope == "" then ""
      elif ($scope | IN("management-group", "subscription", "rg")) then
        [$scope, ($env.FDAI_OBSERVE_MANAGEMENT_GROUP // ""), ($env.FDAI_OBSERVE_RGS // ""), ($env.FDAI_OBSERVE_TARGETS // "")] | join("|")
      else error("unknown scope") end' <<<"$json" 2>/dev/null
}
