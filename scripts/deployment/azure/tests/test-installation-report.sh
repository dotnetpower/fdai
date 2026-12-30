#!/usr/bin/env bash
# Checks what an installation or update reports to the Release Hub, and how to turn that off. No Azure call.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

SD="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
export TMPDIR="$T" LOG="$T/log"
fail() { echo "FAIL: $*" >&2; exit 1; }
SUB=11111111-2222-3333-4444-555555555555
HUB=https://hub.example.com

mkdir "$T/bin"
cat > "$T/bin/az" <<'MOCK'
#!/usr/bin/env bash
echo "AZ $*" >> "$LOG"
case "$*" in
  "group show "*)
    case "${MOCK_TAG:-}" in
      denied) echo "ERROR: (AuthorizationFailed) no read" >&2; exit 1 ;;
      missing) echo "ERROR: (ResourceGroupNotFound) not found" >&2; exit 3 ;;
      *) echo "${MOCK_TAG:-}" ;;
    esac ;;
  "tag update "*) [[ "${MOCK_TAG_WRITE:-ok}" == "ok" ]] ;;
esac
MOCK
cat > "$T/bin/curl" <<'MOCK'
#!/usr/bin/env bash
while [[ $# -gt 0 ]]; do
  case "$1" in
    --data-binary) echo "BODY $2" >> "$LOG"; shift 2 ;;
    https://*|http://*) echo "URL $1" >> "$LOG"; shift ;;
    *) shift ;;
  esac
done
[[ "${MOCK_HTTP:-202}" != "000" ]] || { printf 000; exit 7; }
printf '%s' "${MOCK_HTTP:-202}"
MOCK
chmod +x "$T/bin/az" "$T/bin/curl"
export PATH="$T/bin:$PATH"

# run <option or -> <hub> <resource group> <version>: the calls of an installation in their real order.
run() {
  : > "$LOG"
  bash -c 'set -euo pipefail; source "$0/lib/az-common.sh"
    [[ "$1" == "-" ]] || fdai_installation_report_option "$1" || exit $?
    fdai_installation_report_resolve t "$2" "$3"
    fdai_installation_report_remember t "$5" "$3"
    fdai_installation_report_send t "$2" "$5" "$3" "Korea Central" "$4" install
    echo finished' "$SD" "$1" "$2" "$3" "$4" "$SUB" 2>&1
}
sent() { grep -q '^URL ' "$LOG"; }

echo "[test] 1. a report holds five values, and names neither the resource group nor the tenant"
out="$(run - "$HUB" RG-Private-Name v0.6.102)" || fail "$out"
grep -qx "URL ${HUB}/v1/installation-reports" "$LOG" || fail "wrong address: $(cat "$LOG")"
body="$(sed -n 's/^BODY //p' "$LOG")"
key="$(printf 'fdai-installation-report-v1:%s:rg-private-name' "$SUB" | sha256sum | awk '{print $1}')"
jq -e --arg key "$key" --arg sub "$SUB" '. == {installation_key:$key, subscription_id:$sub, release_version:"0.6.102",
  region:"koreacentral", operation:"install"}' <<<"$body" >/dev/null || fail "unexpected report: $body"
[[ "${body,,}" != *private-name* ]] || fail "the resource group name was sent"
[[ "$out" == *"are sent to ${HUB}"*"--installation-report off"*"recorded at ${HUB}"* ]] || fail "no notice before the report: $out"
! grep -q 'AZ tag update' "$LOG" || fail "a run without the option must not write a tag"

echo "[test] 2. off sends nothing and is remembered"
out="$(run off "$HUB" rg-a 0.6.102)" || fail "$out"
! sent || fail "a report was sent although it is off"
grep -q "AZ tag update --resource-id /subscriptions/${SUB}/resourceGroups/rg-a --operation Merge --tags fdai-installation-report=off" "$LOG" ||
  fail "the choice was not stored"
out="$(MOCK_TAG=off run - "$HUB" rg-a 0.6.103)" || fail "$out"
! sent || fail "the remembered choice was ignored"
[[ "$out" == *"chosen earlier"* ]] || fail "no hint about the remembered choice: $out"
out="$(MOCK_TAG_WRITE=no run off "$HUB" rg-a 0.6.102)" || fail "a tag that cannot be written stopped the run"
[[ "$out" == *"could not be stored"* && "$out" == *finished ]] || fail "a lost choice needs a warning: $out"
out="$(MOCK_TAG=off run on "$HUB" rg-a 0.6.103)" || fail "$out"
sent || fail "on did not turn the report on again"

echo "[test] 3. a choice that cannot be read counts as off, a new resource group as on"
out="$(MOCK_TAG=denied run - "$HUB" rg-a 0.6.102)" || fail "$out"
! sent || fail "sent without knowing the choice"
MOCK_TAG=missing run - "$HUB" rg-new 0.6.102 >/dev/null
sent || fail "a new installation must report"

echo "[test] 4. a failed report never stops the run"
for code in 000 404 409 500; do
  out="$(MOCK_HTTP="$code" run - "$HUB" rg-a 0.6.102)" || fail "HTTP $code stopped the run"
  [[ "$out" == *"HTTP ${code}"*finished ]] || fail "HTTP $code was not reported: $out"
done

echo "[test] 5. source builds, plain HTTP hubs, and wrong values send nothing"
run - "" rg-a 0.6.102 >/dev/null; ! sent || fail "sent without a Release Hub"
run - http://127.0.0.1:8099 rg-a 0.6.102 >/dev/null; ! sent || fail "sent without TLS"
run - "$HUB" rg-a latest >/dev/null; ! sent || fail "a version that is no release was sent"
rc=0; run maybe "$HUB" rg-a 0.6.102 >/dev/null || rc=$?
[[ "$rc" -eq 2 ]] || fail "a wrong option value must stop with 2 (got $rc)"

echo "[test] 6. both scripts explain the report before anything changes, and send it after the readiness checks"
order() { # order <script> <text>...: the texts appear in this order
  local file="$1" last=0 line text; shift
  for text in "$@"; do
    line="$(grep -nF -- "$text" "$SD/$file" | awk -F: -v last="$last" '$1 > last { print $1; exit }')"
    [[ -n "$line" ]] || fail "$file: '$text' is missing or too early"
    last="$line"
  done
}
order deploy-console-azure.sh 'fdai_installation_report_notice "$RELEASE_HUB_URL"' 'fdai_installation_report_resolve deploy-console-azure' \
  'Proceed with creating these Azure resources?' 'az group create -n "$RG"' 'fdai_installation_report_remember deploy-console-azure' \
  'fdai_installation_report_send deploy-console-azure'
[[ "$(grep -cF 'fdai_installation_report_send deploy-console-azure' "$SD/deploy-console-azure.sh")" -eq \
  "$(grep -cF 'if ! report_install_readback' "$SD/deploy-console-azure.sh")" ]] || fail "an end of the installation doesn't report"
order update-console-azure.sh 'fdai_installation_report_resolve update-console-azure' 'Proceed with updating' \
  'fdai_installation_report_remember update-console-azure' '] READY: updated'
[[ "$(tail -n 1 "$SD/update-console-azure.sh")" == "report_installation" ]] || fail "the update must report last"
echo "[test] PASS: installation report"
