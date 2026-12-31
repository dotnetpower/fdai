# shellcheck shell=bash
# Role assignments that this deployment could not make, so that the Console can list them.
#
# A missing right of the installing account never stops the installation, as long as the Console can start
# without the role. What the Console needs to start (its images, its secrets, its database storage) still
# pauses the installation, because nobody could open the Console to finish the rest.
#
# The rows are in a file, because several role steps run at the same time in subshells.
# Needs: lib/az-common.sh.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

if [[ -n "${_FDAI_ACCESS_RECORD_LOADED:-}" ]]; then
  return 0
fi
_FDAI_ACCESS_RECORD_LOADED=1

FDAI_ACCESS_FILE=""

fdai_access_start() {
  FDAI_ACCESS_FILE="$(mktemp "${TMPDIR:-/tmp}/.fdai-access-XXXXXX")"
}

# fdai_access_pending <component> <identity name> <principal id> <role name> <scope> <purpose key>
fdai_access_pending() {
  [[ -n "$FDAI_ACCESS_FILE" ]] || return 0
  jq -cn --arg c "$1" --arg n "$2" --arg p "$3" --arg r "$4" --arg s "$5" --arg w "$6" \
    '{c: $c, n: $n, p: $p, r: $r, s: $s, w: $w}' >> "$FDAI_ACCESS_FILE"
}

# Prints the rows as one JSON array. A step that was repeated has its row once.
fdai_access_json() {
  if [[ -n "$FDAI_ACCESS_FILE" && -s "$FDAI_ACCESS_FILE" ]]; then
    jq -cs 'unique_by([.p, .r, .s]) | .[:300]' "$FDAI_ACCESS_FILE"
  else
    echo '[]'
  fi
}

# The setting of the Console. It is empty when nothing is missing, so a later run clears an older list.
fdai_access_env() {
  local rows
  rows="$(fdai_access_json)"
  if [[ "$rows" == "[]" ]]; then
    echo "FDAI_PENDING_ACCESS_B64="
  else
    echo "FDAI_PENDING_ACCESS_B64=$(printf '%s' "$rows" | base64 | tr -d '\n' | tr '+/' '-_')"
  fi
}

# Prints the commands with which an administrator gives the missing roles, or nothing when none is missing.
# One block covers all roles with the same scopes, so that the text stays short with many subscriptions.
fdai_access_cli() {
  fdai_access_json | jq -r '
    def words: map("\"\(.)\"") | join(" ");
    if length == 0 then empty else
      "# Run once as Owner, User Access Administrator or Role Based Access Control Administrator.",
      (group_by([.n, .p, .r]) | map({n: .[0].n, c: .[0].c, r: .[0].r, ids: (.[0].p | split(",") | map(select(. != ""))), scopes: map(.s)})
        | group_by([.n, .ids, .r == "Group member", .scopes])[] | .[0] as $row | map(.r) as $roles
        | "", "# \($row.n): \($roles | join(", "))",
          if $row.r == "Group member" then
            "# An owner of the group or a Groups Administrator runs this one.",
            "for id in \($row.ids | words); do az ad group member add --group \"\($row.scopes[0] | split("/") | last)\" --member-id \"$id\"; done"
          else
            "for id in \($row.ids | words); do for scope in \($row.scopes | words); do for role in \($roles | words); do",
            # The readers can be one group, so Azure finds out what the ID is.
            "  az role assignment create --assignee-object-id \"$id\"\(if $row.c == "readers" then "" else " --assignee-principal-type ServicePrincipal" end) --role \"$role\" --scope \"$scope\" -o none",
            "done; done; done"
          end)
    end'
}

# fdai_access_console_current : whether the Console app in the JSON on stdin has the list of this run
fdai_access_console_current() {
  local want
  want="$(fdai_access_env)"
  jq -e --arg want "${want#*=}" '([(.properties.template.containers[0].env // [])[] | select(.name == "FDAI_PENDING_ACCESS_B64") | .value][0] // "") == $want' >/dev/null
}

# The object IDs of the account that installs and of the accounts of FDAI, for the Core container. Core uses them
# to tell the roles of this installation from any other role. Without every part Core reports each role by itself.
# fdai_installation_accounts <installer> <part>=<object id>...: prints the setting, or nothing.
fdai_installation_accounts() {
  local guid='^[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}$' out="installer=${1,,}" pair
  [[ "$1" =~ $guid ]] || return 0
  shift
  for pair in "$@"; do
    if [[ "${pair#*=}" =~ $guid ]]; then out+=",${pair,,}"; fi
  done
  printf 'FDAI_INSTALLATION_ACCOUNTS=%s\n' "$out"
}

# What the installation did besides giving roles, for the Core container. Azure does not record what was asked for
# in these acts. So the resource and the seconds are noted here, and Core compares them with the Activity Log.
# The notes are in a file, because the steps run in subshells.
FDAI_ACTS_FILE=""

fdai_installation_acts_start() {
  FDAI_ACTS_FILE="$(mktemp "${TMPDIR:-/tmp}/.fdai-acts-XXXXXX")"
}

# fdai_installation_act <ai-account|ai-model|log-key|peering> <second before it> <resource id> : notes an act that
# just succeeded. A change of what was there before belongs to the notes as well, because Azure logs it the same.
fdai_installation_act() {
  [[ -n "$FDAI_ACTS_FILE" && "$2" =~ ^[0-9]+$ && "$3" =~ ^/subscriptions/[^,@[:space:]]+$ ]] || return 0
  printf '%s@%s-%s@%s\n' "$1" "$2" "$(date +%s)" "$3" >> "$FDAI_ACTS_FILE"
}

# Prints the setting, or nothing. Core reads 20 notes at most.
fdai_installation_acts() {
  [[ -n "$FDAI_ACTS_FILE" && -s "$FDAI_ACTS_FILE" ]] || return 0
  printf 'FDAI_INSTALLATION_ACTS=%s\n' "$(head -n 20 "$FDAI_ACTS_FILE" | paste -sd, -)"
}

# The object ID of the account that is signed in now, from its token.
fdai_signed_in_oid() { # <subscription>
  local payload
  payload="$(command az account get-access-token --subscription "$1" --resource "${FDAI_ARM_ENDPOINT:-https://management.azure.com}" --query accessToken -o tsv 2>/dev/null </dev/null \
    | cut -d. -f2 | tr '_-' '/+')" || return 0
  while (( ${#payload} % 4 )); do payload+="="; done
  base64 -d <<<"$payload" 2>/dev/null | jq -r '.oid // empty' 2>/dev/null || true
}

# Who installed FDAI, for an update of an installation that did not note it: the account that gave Core its first
# role. It counts only when FDAI knows that account by itself, as its recorded maintainer or as the account that
# runs this update. Otherwise nothing is printed, and Core reports every role by itself as before.
# fdai_installer_of <principal of Core> <subscription> <known object id>...
fdai_installer_of() {
  local first known
  first="$(az role assignment list --all --assignee-object-id "$1" --fill-principal-name false --subscription "$2" -o json 2>/dev/null </dev/null \
    | jq -r '[.[]? | select((.createdOn // "") != "" and (.createdBy // "") != "")] | sort_by(.createdOn) | .[0].createdBy // empty' 2>/dev/null)" || return 0
  [[ -n "$first" ]] || return 0
  shift 2
  for known in "$@"; do
    if [[ "${known,,}" == "${first,,}" ]]; then printf '%s\n' "${first,,}"; return 0; fi
  done
}

# The roles that the lifecycle agent needs on Container Apps, as "<role name>|<scope>" lines. It changes the apps
# and the migration job of its own resource group, gives that job the identity of Core, and copies images
# into the registry. Tested against every request that the agent sends.
fdai_agent_roles() { # <resource group id> <registry id> <Core identity id>
  printf '%s|%s\n' \
    "Container Apps Contributor" "$1" \
    "Container Apps Jobs Contributor" "$1" \
    "Managed Identity Operator" "$3" \
    "Container Registry Data Importer and Data Reader" "$2"
}
