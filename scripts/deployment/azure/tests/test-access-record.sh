#!/usr/bin/env bash
# Offline tests for lib/access-record.sh and the role step that never stops the installation. No Azure calls.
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
