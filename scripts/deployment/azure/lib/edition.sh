#!/usr/bin/env bash
# Edition choice of update-console-azure.sh (--edition). An edition decides which menus the Console and the
# Operator API offer. Without --edition an update keeps the installed one.
#
# Sourced by update-console-azure.sh, which provides app_env_json, set_app_env, APP_NAMES, CURRENT_IMAGES,
# T_COMP, T_NAME and T_TGT_IMG.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

EDITION_WANTED=""
EDITION_PENDING=0
EDITION_CHANGED=0
EDITION_CURRENT=""
EDITION_STATUS="not checked"
EDITION_WARNING=""
EDITION_APPS=(operator-service console-v1)
EDITION_KEYS=(FDAI_STENCIL_EDITION FDAI_STENCIL_ID FDAI_STENCIL_ENFORCE_INACTIVE_MENUS FDAI_STENCIL_ENABLED_PANELS)
declare -A EDITION_ENV=()

# fdai_edition_id <name>: the full name of an edition, or 1 for an unknown one.
fdai_edition_id() {
  case "${1,,}" in
    lite | lite-observe-alert) echo lite-observe-alert ;;
    standard | standard-sre) echo standard-sre ;;
    enterprise | full | full-enterprise) echo full-enterprise ;;
    *) return 1 ;;
  esac
}

# fdai_edition_of <env JSON>: the edition that these settings give, `custom` for an own selection of menus, or
# full-enterprise when nothing limits the menus.
fdai_edition_of() {
  local value name
  value() { jq -r --arg k "$1" '[.[] | select(.name == $k) | .value // ""] | last // "" | gsub("^\\s+|\\s+$"; "")' <<<"$2"; }
  if [[ -n "$(value FDAI_STENCIL_ENABLED_PANELS "$1")" || -n "$(value FDAI_STENCIL_PROFILE_FILE "$1")" ]]; then
    echo custom
    return
  fi
  for name in FDAI_STENCIL_EDITION FDAI_STENCIL_ID; do
    value="$(value "$name" "$1")"
    [[ -n "$value" ]] || continue
    fdai_edition_id "$value" || echo custom
    return
  done
  echo full-enterprise
}

# fdai_edition_report <result>: one line for Lifecycle Hub.
fdai_edition_report() {
  jq -cnr --arg c "$EDITION_CURRENT" --arg t "${EDITION_WANTED:-$EDITION_CURRENT}" --arg r "$1" \
    '"FDAI_EDITION_JSON=" + ({current: $c, target: $t, result: $r} | tojson)'
}

inspect_edition() {
  local comp env_json reason="" found
  for comp in "${EDITION_APPS[@]}"; do
    [[ -n "${APP_NAMES[$comp]:-}" ]] || { reason="${comp} was not found"; break; }
    env_json="$(app_env_json "$comp" || true)"
    [[ -n "$env_json" && "$env_json" != "null" ]] || { reason="the settings of ${comp} could not be read"; break; }
    if jq -e 'any(.[]; (.name | startswith("FDAI_STENCIL_")) and (.secretRef // .valueFrom) != null)' <<<"$env_json" >/dev/null; then
      reason="${comp} reads its edition from a secret or ConfigMap"
      break
    fi
    if jq -e 'any(.[]; .name == "FDAI_STENCIL_PROFILE_FILE" and (.value // "") != "")' <<<"$env_json" >/dev/null && [[ -n "$EDITION_WANTED" ]]; then
      reason="${comp} reads its menus from a profile file"
      break
    fi
    EDITION_ENV[$comp]="$env_json"
    found="$(fdai_edition_of "$env_json")"
    # The Console decides what a person sees.
    EDITION_CURRENT="$found"
    [[ -z "$EDITION_WANTED" || "$found" == "$EDITION_WANTED" ]] || EDITION_PENDING=1
  done
  if [[ -n "$reason" ]]; then
    EDITION_PENDING=0
    EDITION_CURRENT=""
    EDITION_STATUS="not checked (${reason})"
    if [[ -n "$EDITION_WANTED" ]]; then
      echo "ERROR: --edition cannot be applied: ${reason}." >&2
      exit 2
    fi
    return 0
  fi
  EDITION_STATUS="${EDITION_CURRENT} (kept)"
  [[ "$EDITION_PENDING" -eq 0 ]] || EDITION_STATUS="${EDITION_CURRENT} -> ${EDITION_WANTED} (--edition)"
  fdai_edition_report "$([[ "$EDITION_PENDING" -eq 1 ]] && echo planned || echo kept)"
}

# edition_image <component>: the image that the app runs at this point of the update.
edition_image() {
  local i img="${CURRENT_IMAGES[$1]:-}"
  for i in "${!T_COMP[@]}"; do
    [[ "${T_COMP[$i]}" == "$1" && "${T_NAME[$i]}" == "${APP_NAMES[$1]}" ]] && img="${T_TGT_IMG[$i]}"
  done
  printf '%s' "$img"
}

# Puts the settings from before this run back into both apps.
restore_edition() {
  [[ "$EDITION_CHANGED" -eq 1 ]] || return 0
  local comp key old rc=0
  echo "[update-console-azure] Restoring the edition ${EDITION_CURRENT}..." >&2
  for comp in "${EDITION_APPS[@]}"; do
    old=()
    # An empty value reads as "not set" in both apps, so restoring needs no separate removal.
    for key in "${EDITION_KEYS[@]}"; do
      old+=("${key}=$(jq -r --arg k "$key" '[.[] | select(.name == $k) | .value // ""] | last // ""' <<<"${EDITION_ENV[$comp]}")")
    done
    set_app_env "$comp" "${APP_NAMES[$comp]}" "$(edition_image "$comp")" "${old[@]}" || rc=1
  done
  EDITION_CHANGED=0
  return "$rc"
}

# Sets the edition of both apps after the rollout. When one of them does not start, both get the earlier edition
# back and the update goes on: a new version with the old menus is a working installation.
apply_edition_if_needed() {
  [[ "$EDITION_PENDING" -eq 1 ]] || return 0
  local comp
  echo "[update-console-azure] Changing the edition: ${EDITION_CURRENT} -> ${EDITION_WANTED}..."
  EDITION_CHANGED=1
  ROLLOUT_BEGAN="$(date -u +%Y-%m-%dT%H:%M:%SZ)" # the apps restart, so an earlier status code is old
  for comp in "${EDITION_APPS[@]}"; do
    if set_app_env "$comp" "${APP_NAMES[$comp]}" "$(edition_image "$comp")" "FDAI_STENCIL_EDITION=${EDITION_WANTED}" \
      "FDAI_STENCIL_ID=${EDITION_WANTED}" FDAI_STENCIL_ENFORCE_INACTIVE_MENUS=1 FDAI_STENCIL_ENABLED_PANELS=; then
      continue
    fi
    EDITION_WARNING="the edition was NOT changed: ${APP_NAMES[$comp]} did not become ready with it, so ${EDITION_CURRENT} was restored."
    print_edition_warning
    restore_edition || return 1
    fdai_edition_report failed
    return 0
  done
  echo "[update-console-azure] Verified: ${APP_NAMES[operator-service]} and ${APP_NAMES[console-v1]} are ready with the edition ${EDITION_WANTED}."
  fdai_edition_report changed
}

print_edition_warning() {
  [[ -z "$EDITION_WARNING" ]] || echo "[update-console-azure] WARNING: ${EDITION_WARNING}" >&2
}
