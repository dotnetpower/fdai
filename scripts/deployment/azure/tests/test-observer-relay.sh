#!/usr/bin/env bash
# Checks the AKS observer settings of deploy-console-azure.sh: the key in Core, and the relay in the Console.
# Runs the functions extracted from the script; no Azure or Kubernetes call is made.
set -euo pipefail

SD="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SCRIPT="$SD/deploy-console-azure.sh"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }
eq() { [[ "$1" == "$2" ]] || fail "$3: got '$1', want '$2'"; }

eval "$(awk '/^(resolve_observer_relay|observer_relay_env)\(\) \{/ {on=1} on {print} /^\}/ {on=0}' "$SCRIPT")"
# shellcheck source=../lib/az-common.sh
source "$SD/lib/az-common.sh"

echo "[test] 1. off by default, and a rerun without the option keeps the choice"
on='[{"name":"FDAI_OBSERVER_RELAY","value":"1"}]'
for case in "|[]|off" "||off" "|$on|on" "off|$on|off" "on|[]|on"; do
  IFS='|' read -r OBSERVER_RELAY recorded want <<<"$case"
  resolve_observer_relay <<<"$recorded"
  eq "$OBSERVER_RELAY" "$want" "option and record '$case'"
done

echo "[test] 2. the Console gets the relay settings only while it is on"
OBSERVER_RELAY=off; eq "$(observer_relay_env console.example 20.0.0.4/32)" "" "off"
OBSERVER_RELAY=on
eq "$(observer_relay_env console.example 20.0.0.4/32 | tr '\n' ' ')" \
  "FDAI_OBSERVER_RELAY=1 FDAI_OBSERVER_GATEWAY_ORIGIN=https://console.example FDAI_OBSERVER_GATEWAY_CIDRS=20.0.0.4/32 " "on"
eq "$(observer_relay_env "" "")" "FDAI_OBSERVER_RELAY=1" "no public address yet"

echo "[test] 3. the sign-in exceptions are all there, or none"
auth() { jq -cn '{properties:{globalValidation:{excludedPaths:$ARGS.positional}}}' --args /healthz "$@"; }
match() { local rc=0; fdai_easy_auth_observer_paths_match "$1" || rc=$?; [[ "$rc" -eq 0 ]] && echo yes || echo no; }
eq "$(auth "${FDAI_OBSERVER_PATHS[@]}" | match on)" yes "all open"
eq "$(auth "${FDAI_OBSERVER_PATHS[@]:1}" | match on)" no "one closed"
eq "$(auth | match off)" yes "none open"
eq "$(auth "${FDAI_OBSERVER_PATHS[0]}" | match off)" no "one left open"

echo "[test] 4. the same paths as in the services, and never the enrollment"
eq "$(awk '/OBSERVER_SIGNED_PATHS: / {on=1; next} on && /\];/ {exit} on {gsub(/[ ",]/, ""); print}' \
  "$SD/../../../crates/contracts/fdai-contracts/src/aks_outbound_connector.rs" | sort | tr '\n' ' ')" \
  "$(printf '%s\n' "${FDAI_OBSERVER_PATHS[@]}" | sort | tr '\n' ' ')" "paths"
[[ "${FDAI_OBSERVER_PATHS[*]}" != *enrollments* ]] || fail "enrollment must need a sign-in"

echo "[test] 5. wiring: only Core receives the key, on both runtimes"
eq "$(grep -c 'FDAI_KV_OBSERVER_KEY_SECRET' "$SCRIPT")" 5 "uses of the key"
grep -Fq '"${UAMI_CORE_PRINCIPAL}|${FDAI_KV_OBSERVER_KEY_SECRET}"' "$SCRIPT" || fail "Core may not read the key"
grep -Eq 'CONSOLE_PRINCIPAL.*OBSERVER_KEY|OPERATOR_PRINCIPAL.*OBSERVER_KEY' "$SCRIPT" && fail "only Core may read the key"
eq "$(grep -c '^ *fdai_kv_ensure_observer_key$' "$SCRIPT")" 2 "the key is created on both runtimes"
grep -Fq '"$FDAI_KV_OBSERVER_KEY_SECRET" installation-credential' "$SD/console-installation-licensing.sh" || fail "a licensed Core has no key"
if bash "$SCRIPT" --dry-run --resource-group rg-x --observer-relay maybe > "$T/out" 2>&1; then fail "an unknown value must be rejected"; fi
grep -Fq "must be 'on' or 'off'" "$T/out" || fail "no reason for the rejected value"

echo "PASS: AKS observer settings"
