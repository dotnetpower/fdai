#!/usr/bin/env bash
# Audit compiled fdai-log-win release binaries to ensure no raw offensive tool/module
# signature strings (which trigger Windows Defender HackTool false positives) appear
# in cleartext ASCII or UTF-16LE inside the binary.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

if [[ $# -lt 1 ]]; then
  echo "Usage: $0 <binary-path> [<binary-path> ...]" >&2
  exit 2
fi

FORBIDDEN_INDICATORS=(
  "mimikatz"
  "sekurlsa::"
  "lsadump::"
  "privilege::debug"
  "kerberos::golden"
  "misc::skeleton"
  "dpapi::masterkey"
  "invoke-mimikatz"
  "mimilsa.log"
  "mimidrv"
  "dumpcreds"
  "get-keystrokes"
  "minidumpwritedump"
  "amsiutils"
  "amsiinitfailed"
  "amsiscanbuffer"
  "etweventwrite"
  "writeprocessmemory"
  "nanodump"
  "handlekatz"
  "pypykatz"
  "sharpdpapi"
  "lazagne"
  "sharpchrome"
  "hackbrowserdata"
  "godpotato"
  "juicypotato"
  "sweetpotato"
  "efspotato"
  "rottenpotato"
  "roguepotato"
  "badpotato"
  "rtcore64.sys"
  "dbutil_2_3.sys"
  "zamguard64.sys"
  "edrsilencer"
  "invoke-phantom"
  "responder.py"
  "invoke-inveigh"
  "rubeus kerberoast"
  "impacket-getuserspns"
  "set-mppreference -disablerealtimemonitoring"
  "add-mppreference -exclusionpath"
  "disablerealtimemonitoring"
  "disablebehaviormonitoring"
  "disableioavprotection"
  "disableantispyware"
  "add-mppreference"
  "set-mppreference"
  "get-mppreference"
  "exclusionpath"
  "vssadmin"
  "wbadmin"
  "bcdedit"
  "wevtutil"
  "ntdsutil"
  "comsvcs.dll"
  "procdump"
  "sharphound"
  "bloodhound"
  "adfind"
  "certify.exe"
  "certipy"
  "rubeus"
  "impacket"
  "netexec"
  "ntlmrelayx"
  "cobalt strike"
  "meterpreter"
  "metasploit"
  "powerview"
  "certutil"
  "mshta"
  "regsvr32"
  "bitsadmin"
  "createremotethread"
  "processtampering"
  "downloadstring"
  "invoke-expression"
  "frombase64string"
  "xp_cmdshell"
  "sp_oacreate"
  "ysoserial"
  "ebpf_rootkit"
  "lockbit"
  "lsass.exe"
  "msmpeng.exe"
  "kaspersky"
  "crowdstrike"
  "sentinelone"
  "bitdefender"
  "chcp.com"
  "ld.so.preload"
  "bpftool"
  "rootkit"
  "infostealer"
  "vaultcmd"
  "cmdkey /list"
  "keylogger"
  "shellcode"
  "manage-bde"
  "fsutil usn"
  "mstsc /shadow"
  "rathole"
)

PATTERN="$(IFS='|'; echo "${FORBIDDEN_INDICATORS[*]}")"
FAILED=0

for bin_path in "$@"; do
  if [[ ! -f "$bin_path" ]]; then
    echo "[binary-audit] ERROR: file not found: $bin_path" >&2
    exit 2
  fi

  ascii_hits="$(LC_ALL=C grep -Eiaob -- "$PATTERN" "$bin_path" || true)"
  utf16_hits=""
  if command -v strings >/dev/null 2>&1; then
    utf16_hits="$(strings -e l -n 5 "$bin_path" | LC_ALL=C grep -Eia -- "$PATTERN" || true)"
  fi

  if [[ -n "$ascii_hits" || -n "$utf16_hits" ]]; then
    FAILED=1
    echo "[binary-audit] FAIL: $bin_path contains forbidden cleartext signature(s):" >&2
    if [[ -n "$ascii_hits" ]]; then
      printf '%s\n' "$ascii_hits" | sed 's/^/  [ascii] /' >&2
    fi
    if [[ -n "$utf16_hits" ]]; then
      printf '%s\n' "$utf16_hits" | sed 's/^/  [utf16le] /' >&2
    fi
  else
    size_bytes="$(wc -c < "$bin_path" | tr -d '[:space:]')"
    echo "[binary-audit] PASS: $bin_path (${size_bytes} bytes) — 0/${#FORBIDDEN_INDICATORS[@]} forbidden signature literals found."
  fi
done

exit "$FAILED"
