# FDAI software list. Reads names and versions of installed software and prints them.
# It changes no file and no setting, starts no program of this machine that it looks at, and opens no connection.
# ROOT is the folder to look at, or empty for the whole machine.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

export LC_ALL=C PATH=/usr/sbin:/usr/bin:/sbin:/bin
renice -n 19 -p $$ >/dev/null 2>&1; ionice -c 3 -p $$ >/dev/null 2>&1
T=$(printf '\t')
say() { printf '%s' "$1"; shift; for v in "$@"; do printf '\t%s' "$(printf '%s' "$v" | tr -d '\000-\037')"; done; printf '\n'; }
release() { sed -n "s/^$1=//p" /etc/os-release 2>/dev/null | head -n 1 | tr -d "\"'"; }
packages() {
  if [ -s /var/lib/dpkg/status ]; then
    awk 'function out() { if (p != "" && v != "" && ok) { split(s, a, " "); n = a[1] == "" ? p : a[1]; w = a[2]; gsub(/[()]/, "", w); print "deb\t" n "\t" (w == "" ? v : w) } p = s = v = ""; ok = 0 }
      /^Package: / { p = $2 } /^Status: / { ok = $4 == "installed" } /^Version: / { v = $2 } /^Source: / { s = substr($0, 9) } /^$/ { out() } END { out() }' /var/lib/dpkg/status | sort -u
  elif command -v rpm >/dev/null 2>&1; then
    rpm -qa --qf 'rpm\t%{NAME}\t%{EPOCH}:%{VERSION}-%{RELEASE}\t%{SOURCERPM}\n' 2>/dev/null | grep -v "^rpm${T}gpg-pubkey" | sed 's/(none)://' | sort -u
  elif [ -s /lib/apk/db/installed ]; then
    awk '/^P:/ { p = substr($0, 3) } /^V:/ { v = substr($0, 3) } /^$/ { if (p != "") print "apk\t" p "\t" v; p = "" }' /lib/apk/db/installed | sort -u
  else
    say cut os_packages_unread
  fi
}
# Which programs run, and which .NET runtime they have loaded. Of the arguments only the program file is named.
running() {
  self=$(sed 's/.*) //' /proc/$$/stat | cut -d ' ' -f 4)
  for d in /proc/[0-9]*; do
    [ "$(sed 's/.*) //' "$d/stat" 2>/dev/null | cut -d ' ' -f 4)" = "$self" ] && continue
    exe=$(readlink "$d/exe" 2>/dev/null) || continue
    [ -n "$exe" ] || continue
    unit=$(sed -n 's/.*\/\([^/]*\.service\).*/\1/p' "$d/cgroup" 2>/dev/null | tail -n 1)
    case "$(sed -n 's/^[^:]*:[^:]*://p' "$d/cgroup" 2>/dev/null)" in *docker*|*containerd*|*kubepods*|*libpod*) echo "inside"; continue ;; esac
    cwd=$(readlink "$d/cwd" 2>/dev/null)
    file=$(tr '\000' '\n' < "$d/cmdline" 2>/dev/null | sed 1d | grep -iE '\.(dll|jar|war|js|mjs|cjs|py)$' | head -n 1)
    case "$file" in ''|/*) ;; *) file="$cwd/$file" ;; esac
    case "$exe$file" in /usr/lib/systemd/*|/lib/systemd/*) continue ;; esac
    say svc "${unit:-$(basename "$exe")}" "${exe% (deleted)}" "$file"
    grep -oE '/[^ ]*/shared/Microsoft\.[A-Za-z]+\.App/[0-9][^/]*' "$d/maps" 2>/dev/null | sort -u | while IFS= read -r used; do say use "${unit:-$(basename "$exe")}" "$used"; done
  done | sort -u
}
places() {
  if [ -n "$ROOT" ]; then echo "$ROOT"; else awk '$3 ~ /^(ext[234]|xfs|btrfs|zfs|nfs4?|overlay|jfs)$/ && $2 !~ /^\/(proc|sys|dev|run|boot|snap|var\/lib\/(docker|containerd|containers|kubelet))/ { print $2 }' /proc/mounts | sort -u; fi
}
named() { # Name and version at the top level of a package.json, which npm writes with two or more spaces.
  awk '/^[ \t]*"name"[ \t]*:/ && n == "" { n = $0 } /^[ \t]*"version"[ \t]*:/ && v == "" { v = $0 } n != "" && v != "" { exit } END { sub(/^[^:]*:[ \t]*"/, "", n); sub(/".*/, "", n); sub(/^[^:]*:[ \t]*"/, "", v); sub(/".*/, "", v); if (n != "" && v != "") print n "\t" v }' "$1"
}
dotnet() { grep -aoE '"[A-Za-z0-9._-]+/[0-9][0-9A-Za-z.+-]*": *\{[^}]{0,40}"type": *"(package|runtimepack)"' | sed -E 's/^"([^"]*)".*"(package|runtimepack)"$/\2\t\1/' | sort -u; }
program() { # A Go or a single-file .NET program carries its list inside.
  case "$(head -c 4 "$1" 2>/dev/null | od -An -tx1 | tr -d ' \n')" in 7f454c46|4d5a*) ;; *) return ;; esac
  if grep -aqm1 'Go buildinf:' "$1"; then
    go=$(grep -aoE 'go1\.[0-9]+(\.[0-9]+)?' "$1" | head -n 1)
    say go "$1" stdlib "${go#go}"
    grep -aoE '(dep|=>)'"$T"'[^'"$T"' ]+'"$T"'v[0-9][^'"$T"' ]*' "$1" | sort -u | while IFS="$T" read -r _ name version; do say go "$1" "$name" "$version"; done
  elif grep -aqm1 'DOTNET_BUNDLE_EXTRACT_BASE_DIR\|DotNetRuntimeDebugHeader' "$1"; then
    found=$(tr '\n\r' '  ' < "$1" | dotnet)
    if [ -n "$found" ]; then printf '%s\n' "$found" | while IFS="$T" read -r kind id; do say net "$1" "$kind" "$id"; done
    elif [ "$(stat -c %s "$1")" -gt 5000000 ]; then say cut program_unread "$1"; fi
  fi
}
jars() {
  python=$(command -v python3 || ls /usr/libexec/platform-python 2>/dev/null)
  if [ -z "$python" ]; then while IFS= read -r f; do say jar "$f" "" "$(basename "$f")" ""; done; say cut jars_by_name; return; fi
  "$python" -I -c '
import io, os, sys, zipfile
def look(data, shown, depth):
    try: z = zipfile.ZipFile(data)
    except Exception: print("cut", "program_unread", shown, sep="\t"); return
    found = False
    for i in z.infolist()[:20000]:
        n = i.filename
        if n.startswith("META-INF/maven/") and n.endswith("/pom.properties") and i.file_size < 65536:
            p = dict(l.split("=", 1) for l in z.read(i).decode("utf-8", "replace").splitlines() if "=" in l)
            v = [p.get(k, "").strip() for k in ("groupId", "artifactId", "version")]
            if all(v): print("jar", shown, *v, sep="\t"); found = True
        elif n.endswith(".jar") and depth < 3 and i.file_size < 200000000:
            look(io.BytesIO(z.read(i)), shown + "!/" + n, depth + 1)
    if not found: print("jar", shown, "", os.path.basename(shown), "", sep="\t")
for f in sys.stdin.read().splitlines():
    if f: look(f, f, 0)
' 2>/dev/null
}
files() {
  places | while IFS= read -r from; do
    find "$from" -xdev \( -path /proc -o -path /sys -o -path /dev -o -path /snap -o -path /var/lib/docker -o -path /var/lib/containerd -o -path /var/lib/containers -o -path /var/lib/kubelet -o -name .git -o -path '/usr/lib/python3/dist-packages' -o -path /usr/share/java -o -path /usr/share/maven-repo -o -path /usr/share/nodejs -o -path '/var/lib/waagent/Microsoft.CPlat.Core.RunCommand*' \) -prune -o \
      \( -type d -path '*/shared/Microsoft.*.App/[0-9]*' ! -path '*/shared/Microsoft.*.App/*/*' -printf 'rt\t%p\n' \) -o \
      -type f \( -name '*.deps.json' ! -path '*/shared/Microsoft.*' ! -path '*/dotnet/sdk/*' -printf 'net\t%p\n' -o -name '*.runtimeconfig.json' ! -path '*/dotnet/sdk/*' -printf 'fw\t%p\n' \
        -o -path '*/node_modules/*' -name package.json -printf 'npm\t%p\n' -o -path '*.dist-info/METADATA' -printf 'py\t%p\n' -o -path '*.egg-info/PKG-INFO' -printf 'py\t%p\n' \
        -o -name '*.[jw]ar' -printf 'jar\t%p\n' -o -name '*.gemspec' -path '*/specifications/*' -printf 'gem\t%p\n' \
        -o -perm /111 -size +900k ! -path '/usr/bin/*' ! -path '/usr/sbin/*' ! -path '/usr/lib/*' ! -path '/usr/libexec/*' ! -name '*.so*' ! -name '*.dll' -printf 'bin\t%p\n' \) 2>/dev/null
  done | sort -u > "$KEEP.files"
  while IFS="$T" read -r kind f; do
    case "$kind" in
      rt) say rt "$f" ;;
      net) tr '\n\r' '  ' < "$f" | dotnet | while IFS="$T" read -r type id; do say net "$f" "$type" "$id"; done ;;
      fw) tr '\n\r' '  ' < "$f" | grep -oE '"name": *"Microsoft\.[A-Za-z]+\.App", *"version": *"[^"]*"' | sed -E 's/.*"(Microsoft[^"]*)".*"([^"]*)"$/\1\t\2/' | while IFS="$T" read -r name version; do say fw "$f" "$name" "$version"; done ;;
      npm) case "$f" in */node_modules/*/node_modules/*|*/node_modules/@*/*/package.json|*/node_modules/*/package.json) up=$(dirname "$(dirname "$f")"); case "$up" in */node_modules|*/node_modules/@*) found=$(named "$f"); [ -n "$found" ] && printf 'npm\t%s\t%s\n' "$f" "$found" ;; esac ;; esac ;;
      py) sed -n 's/^Name: //p;s/^Version: //p;/^$/q' "$f" | tr -d '\r' | paste -s -d "$T" - | sed "s|^|py$T$f$T|" ;;
      gem) b=$(basename "$f" .gemspec); say gem "$f" "${b%-[0-9]*}" "${b##*-}" ;;
      bin) program "$f" ;;
    esac
  done < "$KEEP.files"
  if grep -q "^jar$T" "$KEEP.files"; then sed -n "s/^jar$T//p" "$KEEP.files" | jars; fi
  rm -f "$KEEP.files"
}
list() {
  say v 1
  if [ -z "$ROOT" ]; then
    say os "$(release ID)" "$(release VERSION_ID)" "linux/$(uname -m)" "$(release PRETTY_NAME)"
    running > "$KEEP.run"
    inside=$(grep -c '^inside$' "$KEEP.run"); [ "$inside" -gt 0 ] && say cut containers_inside "$inside"
    grep -v '^inside$' "$KEEP.run"; rm -f "$KEEP.run"
    packages
  else
    # A web app runs in another container than this one. Its log may name the image.
    say os "" "" "linux/$(uname -m)" ""
    ls -t /home/LogFiles/*docker.log 2>/dev/null | head -n 3 | xargs -r grep -ohE '(mcr\.microsoft\.com|mcr\.azk8s\.cn)/appsvc/[a-z0-9_/-]+:[A-Za-z0-9._-]+' 2>/dev/null | tail -n 1 | sed "s/^/image$T/"
  fi
  files | awk '!seen[$0]++'
  say end
}
