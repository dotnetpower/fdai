#!/usr/bin/env bash
# Checks the AKS observer settings of deploy-console-azure.sh: the key in Core, and the relay in the Console.
# Runs the functions extracted from the script; no Azure or Kubernetes call is made.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

SD="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SCRIPT="$SD/deploy-console-azure.sh"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }
eq() { [[ "$1" == "$2" ]] || fail "$3: got '$1', want '$2'"; }

eval "$(awk '/^(resolve_observer_relay|observer_relay_env|recorded_relay_host|remember_core_image|core_image_env)\(\) \{/ {on=1} on {print} /^\}/ {on=0}' "$SCRIPT")"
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
eq "$(recorded_relay_host <<<'[{"name":"A"},{"name":"FDAI_OBSERVER_GATEWAY_ORIGIN","value":"https://console.example"}]')" "console.example" "a rerun keeps the address"
eq "$(recorded_relay_host <<<'[]')" "" "no address recorded"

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

echo "[test] 6. the Console learns the installed Core image, which carries the observer, by digest only"
A="sha256:$(printf 'a1%.0s' {1..32})" B="sha256:$(printf 'b2%.0s' {1..32})"
old="[{\"name\":\"FDAI_CORE_IMAGE\",\"value\":\"acr.example/fdai-core-control-plane@$B\"}]"
ACR_NAME=acr IMAGE_TAG=0.6.40
for case in "tag|$A|0|$A" "tag||0|$B" "tag|$A|1|$B" "digest||1|$A"; do
  IFS='|' read -r kind found closed want <<<"$case"
  application_image() { [[ "$kind" == tag ]] && printf 'acr.example/fdai-core-control-plane:0.6.40' || printf 'acr.example/fdai-core-control-plane@%s' "$A"; }
  az() { [[ "$*" == "acr repository show -n acr --image fdai-core-control-plane:0.6.40 "* ]] && printf '%s' "$found"; }
  CORE_IMAGE_REF="" ACR_DATA_PLANE_UNREACHABLE="$closed"
  remember_core_image
  eq "$(core_image_env <<<"$old")" "FDAI_CORE_IMAGE=acr.example/fdai-core-control-plane@$want" "case '$case'"
done
unset -f az application_image
CORE_IMAGE_REF=""; eq "$(core_image_env <<<"[]")" "" "nothing known"
eq "$(grep -c '"${_CORE_IMAGE_ENV_ARGS\[@\]}"' "$SCRIPT")" 2 "the Console gets the image on both runtimes"
eq "$(grep -n '^remember_core_image$' "$SCRIPT" | wc -l)" 1 "the digest is read before the registry closes"

echo "[test] 7. every way to build the Core image adds the observer, at the path that the Pod starts"
R="$SD/../../.."
for file in scripts/deployment/azure/deploy-console-azure.sh scripts/deployment/azure/publish-console-release.sh \
  deploy_rs/Dockerfile.distroless .github/workflows/container-supply-chain.yml; do
  grep -q -- '--bin fdai-core-control-plane --bin fdai-aks-observer' "$R/$file" || fail "$file builds Core without the observer"
done
for file in scripts/deployment/azure/deploy-console-azure.sh deploy_rs/Dockerfile.distroless; do
  grep -Eq '^COPY .*fdai-aks-observer /usr/local/bin/fdai-aks-observer$' "$R/$file" || fail "$file does not install the observer"
done
grep -Fq '"command": ["/usr/local/bin/fdai-aks-observer"]' "$R"/crates/core/fdai-domain-core/src/aks_outbound_connector/*.rs || fail "the Pod would start Core"

echo "PASS: AKS observer settings"
