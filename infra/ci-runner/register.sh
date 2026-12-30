#!/usr/bin/env bash
# Register one CI VM as a GitHub Actions runner through protected Azure Run Command.
# The registration token travels over stdin and a protected parameter, never an argument.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

usage="usage: register.sh <owner/repository> <subscription-id> <resource-group> <vm-name> <label>"
repo="${1:?$usage}" subscription="${2:?$usage}" group="${3:?$usage}" vm="${4:?$usage}" label="${5:?$usage}"

vm_url="https://management.azure.com/subscriptions/${subscription}/resourceGroups/${group}/providers/Microsoft.Compute/virtualMachines/${vm}"
command_url="${vm_url}/runCommands/register-gh-runner?api-version=2024-07-01"
location="$(az vm show --subscription "$subscription" -g "$group" -n "$vm" --query location -o tsv)"
script="$(dirname "$0")/register-guest.sh"

gh api -X POST "repos/${repo}/actions/runners/registration-token" --jq .token |
  jq -R --rawfile script "$script" --arg location "$location" --arg repo "$repo" --arg name "$vm" --arg pool "$label" '{
    location: $location,
    properties: {
      source: {script: $script},
      parameters: [{name: "REPO", value: $repo}, {name: "RUNNER_NAME", value: $name}, {name: "RUNNER_LABEL", value: $pool}],
      protectedParameters: [{name: "TOKEN", value: .}],
      timeoutInSeconds: 1500
    }
  }' |
  az rest --method put --url "$command_url" --body @/dev/stdin --output none

deadline=$(( $(date +%s) + 1500 ))
while :; do
  view="$(az rest --method get --url "${command_url}&\$expand=instanceView" --query properties.instanceView -o json)"
  state="$(jq -r '.executionState // "Pending"' <<<"$view")"
  case "$state" in
    Succeeded) break ;;
    Pending | Running) ;;
    *) jq -r '"\(.executionState): \(.error // "")"' <<<"$view" >&2; exit 1 ;;
  esac
  (( $(date +%s) < deadline )) || { echo "registration of $vm timed out in state $state" >&2; exit 1; }
  sleep 10
done
az rest --method delete --url "$command_url" --output none
echo "registered $vm"
