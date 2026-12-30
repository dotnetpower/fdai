#!/usr/bin/env bash
# collect-diagnostics.sh against an invented Azure: what is collected, what is hidden, what a failure leaves.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail
AZURE_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }
mask() { jq -Rrs --argjson known "$1" -f "$AZURE_DIR/lib/mask-diagnostics.jq"; }

echo "[test] 1. every kind of name is replaced, always with the same alias"
known='[["sub","Example Payments"],["group","rg-shop"],["res","contoso"],["sub","kim@example.com"]]'
raw='vm-web-01 VM-WEB-01 10.1.2.3:5432 fd12:3456::9 rg-shop example payments KIM@example.com lee@example.org contoso CONTOSO MC_rgshop_aks_koreacentral
https://user:pw@shop.example.co.kr:8443/a?sig=zzz password=abc123 "token": "tok3n" Authorization: Bearer abc.def.ghi 00000000-0000-4000-8000-000000000001 00000000…'
out="$(printf '%s' "$raw" | mask "$known")"
for name in web WEB 10.1 fd12 shop ayments kim KIM lee contoso CONTOSO koreacentral user:pw zzz abc tok3n ghi 00000000; do
  [[ "$out" != *"$name"* ]] || fail "'$name' is left in: $out"
done
[[ "$out" == "name#1 name#1 ip#1:5432 ip#2 group#1 sub#1 "* ]] || fail "aliases: $out"
[[ "$out" == *":8443"* && "$out" == *"id#1 id#1" ]] || fail "port or identifier: $out"

echo "[test] 2. what explains an error stays"
for line in "panicked at services_rs/core-control-plane/src/store.rs:312:9" "GET /api/v1/panel status=502 ms=20 at 2026-12-29T01:12:04Z" \
  "AADSTS50011 12:04:55 version 0.7.5 CrashLoopBackOff after 30s" "[azure-inventory-observer] cycle failed" "management.azure.com answered 429 for Microsoft.App/containerApps"; do
  [[ "$(printf '%s' "$line" | mask '[]')" == "$line" ]] || fail "changed: $(printf '%s' "$line" | mask '[]')"
done

echo "[test] 3. the script only reads, and one failed reading does not stop the rest"
mkdir "$WORK/bin"
cat > "$WORK/bin/az" <<'AZ'
#!/usr/bin/env bash
echo "$*" >> "$AZ_CALLS"
case "$*" in
  "group show"*) [[ "$*" != *missing* ]] || { echo "ResourceGroupNotFound" >&2; exit 3; } ;;
  "resource list"*) echo '["contoso","ca-shop"]' ;;
  "account show"*) echo '["Example Payments","kim@example.com"]' ;;
  "containerapp list"*tsv) echo contoso ;;
  "containerapp list"*) echo '[{"name":"contoso","state":"Running"}]' ;;
  "containerapp replica list"*) echo "AuthorizationFailed for kim@example.com" >&2; exit 1 ;;
  "containerapp logs show"*system*) echo '{"TimeStamp":"2026-12-29 01:02:03","Type":"Warning","Reason":"BackOff","Msg":"Container contoso was terminated, exit code 137","Count":4}' ;;
  "containerapp logs show"*) for n in $(seq 1 60); do echo "quiet line $n"; done; echo "panicked at main.rs:3:1 on vm-x1"; for n in $(seq 1 30); do echo "later line $n"; done ;;
  "aks list"*) : ;;
  "postgres flexible-server list"*tsv) echo "/subscriptions/x/pg-shop1" ;;
  "postgres flexible-server list"*) echo '[{"name":"pg-shop1","state":"Stopped"}]' ;;
  "monitor metrics list"*) echo '[{"metric":"storage_percent","last_hours":[91,92,96]}]' ;;
  *) echo "unexpected: $*" >&2; exit 9 ;;
esac
AZ
chmod +x "$WORK/bin/az"
export AZ_CALLS="$WORK/calls" PATH="$WORK/bin:$PATH"
bash "$AZURE_DIR/collect-diagnostics.sh" -g rg-shop --output "$WORK/out.txt" > "$WORK/said"
file="$(cat "$WORK/out.txt")"
for part in "BackOff Container res#1 was terminated, exit code 137 (4 times)" "panicked at main.rs:3:1" "NOT READ: AuthorizationFailed" '"state":"Stopped"' "96" "later line 30"; do
  [[ "$file" == *"$part"* ]] || fail "'$part' is missing in: $file"
done
[[ "$file" != *"quiet line 3"* ]] || fail "quiet lines are kept"
for name in contoso shop kim vm-x1; do [[ "$file" != *"$name"* ]] || fail "'$name' is left in: $file"; done
[[ "$(stat -c %a "$WORK/out.txt")" == 600 ]] || fail "others can read the file"
grep -q "Nothing was sent" "$WORK/said" || fail "the script does not say that nothing was sent"
if grep -qE " (create|update|delete|start|restart|set|add|remove) " "$WORK/calls"; then fail "the script changes something"; fi

echo "[test] 4. wrong input stops before anything is written"
if bash "$AZURE_DIR/collect-diagnostics.sh" -g rg-shop --output "$WORK/out.txt" 2>/dev/null; then fail "an existing file was replaced"; fi
if bash "$AZURE_DIR/collect-diagnostics.sh" -g missing --output "$WORK/none.txt" > /dev/null 2>&1; then fail "a missing group is no error"; fi
[[ ! -e "$WORK/none.txt" ]] || fail "a file was written"
if bash "$AZURE_DIR/collect-diagnostics.sh" -g rg --k8s-namespace 'a;b' 2>/dev/null; then fail "a wrong namespace was accepted"; fi
echo "[test] PASS: the diagnostics collection checks passed."
