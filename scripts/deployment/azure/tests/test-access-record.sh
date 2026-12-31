#!/usr/bin/env bash
# Offline tests for lib/access-record.sh and the role step that never stops the installation. No Azure calls.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail
SD="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
export TMPDIR="$T"
fail() { echo "FAIL: $*" >&2; exit 1; }
# shellcheck source=../lib/access-record.sh
source "$SD/lib/access-record.sh"
decode() { sed 's/^FDAI_PENDING_ACCESS_B64=//' <<<"$1" | tr -- '-_' '+/' | base64 -d; }

fdai_access_start
[[ "$(fdai_access_env)" == "FDAI_PENDING_ACCESS_B64=" ]] || fail "nothing missing must clear an older list"
for n in 1 2 3; do (fdai_access_pending core id-core p-core Reader "/subscriptions/$n" observe) & done; wait
fdai_access_pending core id-core p-core Reader /subscriptions/1 observe
rows="$(decode "$(fdai_access_env)")"
[[ "$(jq length <<<"$rows")" == 3 ]] || fail "a repeated step must have one row: $rows"
jq -e '.[0] | .c == "core" and .n == "id-core" and .p == "p-core" and .r == "Reader" and .s == "/subscriptions/1" and .w == "observe"' <<<"$rows" >/dev/null || fail "fields: $rows"
echo "PASS missing roles are listed once"

app() { jq -cn --arg v "$1" '{properties:{template:{containers:[{env:(if $v == "" then [] else [{name:"FDAI_PENDING_ACCESS_B64",value:$v}] end)}]}}}'; }
now="$(fdai_access_env)"; now="${now#*=}"
app "$now" | fdai_access_console_current || fail "the same list needs no update"
app "" | fdai_access_console_current && fail "a new list must reach the Console"
app older | fdai_access_console_current && fail "an older list must be replaced"
(fdai_access_start; app "" | fdai_access_console_current) || fail "no list and nothing missing is the same"
(fdai_access_start; [[ -z "$(fdai_access_cli)" ]]) || fail "no commands when nothing is missing"
echo "PASS an older list in the Console is noticed"

# The commands run as they are: every ID gets the role on every scope.
for n in 1 2 3; do fdai_access_pending core id-core p-core "Monitoring Reader" "/subscriptions/$n" observe-more; done
fdai_access_pending readers id-pool "p-1,p-2" Reader /subscriptions/1 observe-fast
fdai_access_pending readers id-pool "p-1,p-2" "Group member" /groups/g-1 observe-fast
cli="$(fdai_access_cli)"
out="$(az() { echo "az $*"; }; eval "$cli")"
[[ "$(grep -c -- '--assignee-object-id p-core --assignee-principal-type ServicePrincipal --role Reader --scope /subscriptions/[123] ' <<<"$out")" == 3 ]] || fail "roles of Core: $out"
[[ "$(grep -c -- '--role Monitoring Reader --scope' <<<"$out")" == 3 && "$(grep -c 'id-core' <<<"$cli")" == 1 ]] || fail "roles with the same scopes share one block: $cli"
[[ "$(grep -c -- '--assignee-object-id p-[12] --role Reader --scope /subscriptions/1 ' <<<"$out")" == 2 ]] || fail "roles of the readers: $out"
grep -qx -- 'az ad group member add --group g-1 --member-id p-2' <<<"$out" || fail "group members: $out"
echo "PASS an administrator can run the commands"

roles="$(fdai_agent_roles /rg /acr /core)"
! grep -qE '^(Contributor|Owner|User Access Administrator)\|' <<<"$roles" || fail "a broad role: $roles"
[[ "$(wc -l <<<"$roles")" == 4 ]] || fail "roles: $roles"
grep -qx 'Managed Identity Operator|/core' <<<"$roles" || fail "only the identity of Core"
echo "PASS the lifecycle agent has narrow roles"

eval "$(awk '/^grant_or_record\(\)/,/^}/' "$SD/deploy-console-azure.sh")"
ensure_role_assignment_with_readback() { [[ "$ROLE_CAN_WAIT" == 1 ]] || exit 9; return 2; }
fdai_access_start
out="$( (grant_or_record operator p-op "AI User" /ai id-op ai-chat || echo "rc=$?") 2>&1)"
[[ "$out" == *"rc=1"* && "$out" == *"az role assignment create"* ]] || fail "$out"
[[ "$(fdai_access_json | jq -r '.[0].w')" == ai-chat ]] || fail "not recorded"
echo "PASS a missing right is recorded and does not stop the run"

me=00000000-0000-0000-0000-0000000000A1; con=00000000-0000-0000-0000-0000000000c1
[[ "$(fdai_installation_accounts "$me" "console=$con" "agent=" "kubelet=x")" == "FDAI_INSTALLATION_ACCOUNTS=installer=${me,,},console=$con" ]] || fail "accounts of the installation"
[[ -z "$(fdai_installation_accounts "" "console=$con")" ]] || fail "without the installer there is no setting"
[[ "$(grep -c '"${_INSTALL_ACCOUNTS_ENV\[@\]}"' "$SD/deploy-console-azure.sh")" == 2 ]] || fail "Core on both runtimes gets the setting"
echo "PASS Core learns who installed FDAI and which accounts belong to it"

# Acts whose requests Azure does not record: the resource and the seconds, also from a step in a subshell.
[[ -z "$(fdai_installation_acts)" ]] || fail "no notes and no setting"
fdai_installation_act log-key 5 /subscriptions/s/x
fdai_installation_acts_start
[[ -z "$(fdai_installation_acts)" ]] || fail "nothing was done yet"
at="$(date +%s)"
(fdai_installation_act log-key "$at" /subscriptions/s/workspaces/log)
fdai_installation_act peering "" /subscriptions/s/x
fdai_installation_act peering "$at" "/subscriptions/s/x,y"
fdai_installation_act peering "$at" ""
[[ "$(fdai_installation_acts)" =~ ^FDAI_INSTALLATION_ACTS=log-key@${at}-[0-9]+@/subscriptions/s/workspaces/log$ ]] || fail "acts: $(fdai_installation_acts)"
[[ "$(grep -c '"${_INSTALL_ACTS_ENV\[@\]}"' "$SD/deploy-console-azure.sh")" == 2 ]] || fail "Core on both runtimes gets the acts"

# The libraries note what they created, and only when it succeeded.
( source "$SD/lib/ai-model.sh"
  SUB_ID=s RG=rg AI_ACCOUNT_NAME=oai FDAI_OPENAI_POLL_SECS=0
  az() { case "$*" in "rest "*) return "${DENY:-0}" ;; *) echo "${STATE:-Succeeded}" ;; esac; }
  openai_time_is_up() { return 1; }
  DENY=1 put_openai_account '{}' >/dev/null || true
  STATE=Failed put_openai_account '{}' >/dev/null || true
  put_openai_account '{}' )
[[ "$(fdai_installation_acts | tr ',' '\n' | grep -c '^ai-account@[0-9]*-[0-9]*@/subscriptions/s/resourceGroups/rg/providers/Microsoft.CognitiveServices/accounts/oai$')" == 1 ]] || fail "AI account: $(fdai_installation_acts)"
grep -qF 'fdai_installation_act ai-model "$from"' "$SD/lib/ai-model.sh" || fail 'the AI model is noted'
[[ "$(grep -cF 'fdai_installation_act peering "$from"' "$SD/lib/network-egress.sh")" == 2 ]] || fail 'both sides of the peering are noted'
echo "PASS Core learns what the installation did besides giving roles"

# An update finds out who installed FDAI from the first role of Core, and only among accounts that it knows.
other=00000000-0000-0000-0000-0000000000e1
az() { [[ "$*" == "role assignment list --all --assignee-object-id p-core "* ]] || return 1; printf '%s' "$ROLES"; }
ROLES="$(jq -cn --arg me "$me" --arg other "$other" '[{createdOn:"2026-03-02", createdBy:$other},{createdOn:"2026-03-01", createdBy:$me}]')"
[[ "$(fdai_installer_of p-core s "" "$other" "$me")" == "${me,,}" ]] || fail "the account of the first role"
[[ -z "$(fdai_installer_of p-core s "" "$other")" ]] || fail "an unknown installer stays unknown"
for ROLES in '' '[]' 'ERROR' '[{"createdOn":"x"}]'; do [[ -z "$(fdai_installer_of p-core s "" "$me")" ]] || fail "no proof in: $ROLES"; done
az() { return 1; }
[[ -z "$(fdai_installer_of p-core s "$me")" ]] || fail "unreadable roles prove nothing"
command() { [[ "$2 $3 $4" == "account get-access-token --subscription" ]] && printf 'h.%s.s' "$(printf '{"oid":"%s"}' "$me" | base64 -w0 | tr -d '=' | tr '+/' '-_')"; }
[[ "$(fdai_signed_in_oid s)" == "$me" ]] || fail "the signed-in account"
command() { return 1; }
[[ -z "$(fdai_signed_in_oid s)" ]] || fail "no token"
unset -f command az
echo "PASS an update names the installer only when it is certain"
