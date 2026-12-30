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
