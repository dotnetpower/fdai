# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

# The same list from the copied disks of another machine. They are attached to this one, which is deleted afterwards.
# Every disk is set to read only before it is opened, and nothing on it is started.
umask 077
KEEP=/run/fdai-software-list; AT=/run/fdai-disk
rm -rf "$KEEP"*; mkdir -p $AT /run/fdai-look
own=$(lsblk -no PKNAME "$(findmnt -no SOURCE /)" | head -n 1)
for d in $(lsblk -dnpo NAME,TYPE | awk '$2 == "disk" { print $1 }'); do
  [ "$d" = "/dev/$own" ] || for p in $(lsblk -lnpo NAME "$d"); do blockdev --setro "$p"; done
done
modprobe -a xfs btrfs 2>/dev/null; vgchange -ay >/dev/null 2>&1; udevadm settle -t 20
parts() { for d in $(lsblk -dnpo NAME,TYPE | awk '$2 == "disk" { print $1 }'); do [ "$d" = "/dev/$own" ] || lsblk -lnpo NAME "$d"; done | sort -u; }
kind() { blkid -p -o value -s TYPE "$1" 2>/dev/null; }
attach() { # Never repairs, never writes, never runs.
  o=ro,nosuid,nodev,noexec
  case "$(kind "$1")" in ext*) o=$o,noload ;; xfs) o=$o,norecovery,nouuid ;; btrfs) o=$o${3:+,$3} ;; *) return 1 ;; esac
  mount -o "$o" "$1" "$2" 2>/dev/null
}
base=
for p in $(parts); do
  case "$(kind "$p")" in BitLocker|crypto_LUKS) locked=1 ;; esac
  attach "$p" /run/fdai-look || continue
  if [ -z "$base" ] && [ -f /run/fdai-look/etc/fstab ] && { [ -e /run/fdai-look/etc/os-release ] || [ -L /run/fdai-look/etc/os-release ]; }; then base=$p; fi
  umount /run/fdai-look
done
if [ -n "$base" ]; then
  attach "$base" $AT
  while read -r src dir type opts _; do
    case "$src$dir" in ''|\#*) continue ;; esac
    case "$dir" in /|none|swap|/boot/efi|/proc*|/sys*|/dev*) continue ;; esac
    case "$type" in ext*|xfs|btrfs|auto) ;; *) continue ;; esac
    p=
    case "$src" in
      UUID=*|LABEL=*|PARTUUID=*|PARTLABEL=*) v=$(printf '%s' "${src#*=}" | tr -d '"'); case "${src%%=*}" in PARTUUID) t=PART_ENTRY_UUID ;; PARTLABEL) t=PART_ENTRY_NAME ;; *) t=${src%%=*} ;; esac
        for q in $(parts); do [ "$(blkid -p -o value -s $t "$q" 2>/dev/null)" = "$v" ] && p=$q; done ;;
      /dev/disk/cloud/azure_resource*) continue ;;
      /dev/mapper/*|/dev/*/*) [ -b "$src" ] && p=$(readlink -f "$src"); [ -n "$p" ] && ! parts | while read -r q; do [ "$(readlink -f "$q")" = "$p" ] && echo yes; done | grep -q yes && p= ;;
    esac
    case "$(realpath -m "$AT$dir")" in $AT/*) ;; *) continue ;; esac
    if [ -z "$p" ] || ! attach "$p" "$AT$dir" "$(printf '%s' "$opts" | tr ',' '\n' | grep '^subvol=')"; then echo "$dir" >> "$KEEP.left"; fi
  done < $AT/etc/fstab
fi
places() { awk -v at=$AT '$2 == at || (index($2, at "/") == 1 && $2 != at "/boot") { print $2 }' /proc/mounts | sort -u; }
[ -e $AT/lib/ld-linux-aarch64.so.1 ] && M=aarch64
K=$(ls $AT/boot 2>/dev/null | sed -n 's/^vmlinuz-\([0-9].*\)/\1/p' | sort -V | tail -n 1)
# The package list is copied first, because it cannot be opened on a disk without the right to write.
for d in $AT/usr/lib/sysimage/rpm $AT/var/lib/rpm; do
  if [ -d "$d" ] && ls "$d" | grep -qE '^(Packages|Packages\.db|rpmdb\.sqlite)$'; then mkdir -p "$KEEP.db"; cp -L "$d"/Packages "$d"/Packages.db "$d"/rpmdb.sqlite* "$KEEP.db/" 2>/dev/null; DB="--dbpath $KEEP.db --nosignature --nodigest"; break; fi
done
[ -n "$DB" ] || rpm() { return 1; }
if [ -n "$DB" ]; then
  # The program of this machine reads only the newest of the three forms of the list, so the older two are read here.
  packages() {
    if [ -s "$KEEP.db/rpmdb.sqlite" ]; then rpm $DB -qa --qf '%{NAME}\t%{EPOCH}\t%{VERSION}\t%{RELEASE}\t%{ARCH}\t%{SOURCERPM}\n' 2>/dev/null
    else python3 -I -c '
import glob, struct, sys
def header(b):
    n, size = struct.unpack(">II", b[:8]); data = b[8 + n * 16:8 + n * 16 + size]; got = {}
    for i in range(min(n, 10000)):
        tag, kind, at, _ = struct.unpack(">4I", b[8 + i * 16:24 + i * 16])
        if tag in (1000, 1001, 1002, 1022, 1044): got[tag] = data[at:data.index(0, at)].decode("utf-8", "replace")
        elif tag == 1003: got[tag] = str(struct.unpack(">I", data[at:at + 4])[0])
    if 1000 in got and 1001 in got: print(*[got.get(t, "(none)") for t in (1000, 1003, 1001, 1002, 1022, 1044)], sep="\t")
def berkeley(f):
    page = struct.unpack("<I", f[20:24])[0]
    def at(n): return f[n * page:(n + 1) * page]
    for n in range(1, len(f) // page):
        p = at(n); count, kind = struct.unpack("<H", p[20:22])[0], p[25]
        if kind not in (2, 13): continue
        starts = struct.unpack("<%dH" % count, p[26:26 + 2 * count])
        for i in range(1, count, 2):
            s = starts[i]
            if p[s] == 1: yield p[s + 1:starts[i - 1]]
            elif p[s] == 3:
                follow, size = struct.unpack("<II", p[s + 4:s + 12]); blob = b""
                while follow and len(blob) < size:
                    q = at(follow); blob += q[26:26 + struct.unpack("<H", q[22:24])[0]]; follow = struct.unpack("<I", q[16:20])[0]
                yield blob
def slots(f):
    for i in range(32, struct.unpack("<I", f[12:16])[0] * 4096, 16):
        magic, number, block, blocks = struct.unpack("<4sIII", f[i:i + 16])
        if magic == b"Slot" and number and block: yield f[block * 16 + 16:block * 16 + 16 + struct.unpack("<I", f[block * 16 + 12:block * 16 + 16])[0]]
for name in glob.glob(sys.argv[1] + "/Packages*"):
    f = open(name, "rb").read()
    for blob in slots(f) if f[:4] == b"RpmP" else berkeley(f) if f[12:16] == b"\x61\x15\x06\x00" else []:
        if len(blob) > 24: header(blob)
' "$KEEP.db" 2>/dev/null; fi > "$KEEP.rpm"
    # fdai-ignore: fdai-ql/shell-code-injection reason=the awk program is constant text in single quotes, and what it prints is only data
    awk -F '\t' '$1 != "gpg-pubkey" { print "rpm\t" $1 "\t" ($2 == "(none)" ? "" : $2 ":") $3 "-" $4 "\t" $6; n++ } END { if (!n) print "cut\tos_packages_unread" }' "$KEEP.rpm" | sort -u
  }
  kernel() {
    # fdai-ignore: fdai-ql/shell-code-injection reason=the awk program is constant text in single quotes, and what it prints is only data
    awk -F '\t' -v k="$K" '($3 "-" $4 "." $5 == k || $3 "-" $4 == k) && $1 ~ /^kernel(-core|-azure|-default|-rt|-rt-core|-uek|-uek-core)?$/ { sub(/-core$/, "", $1); print "kern\t" $1 "\t" $3 "-" $4; found = 1; exit } END { if (!found) print "cut\tkernel_unread\t" k }' "$KEEP.rpm"
  }
fi
# What starts with the machine, because nothing runs on a copied disk.
real() { # Follows the links of the copied disk without leaving it.
  f=$1
  for _ in 1 2 3 4 5; do l=$(readlink "$AT$f") || break; case "$l" in /*) f=$l ;; *) f=$(realpath -ms "$(dirname "$f")/$l") ;; esac; done
  printf '%s' "$f"
}
running() {
  for l in $AT/etc/systemd/system/*.wants/*.service; do
    unit=$(basename "$l")
    for d in etc/systemd/system usr/lib/systemd/system lib/systemd/system; do
      u="$AT/$d/$unit"; [ -f "$u" ] || u="$AT/$d/$(printf '%s' "$unit" | sed 's/@.*\.service$/@.service/')"
      [ -f "$u" ] && [ ! -L "$u" ] || continue
      grep -q '^Type=oneshot' "$u" && break
      line=$(sed -n 's/^ExecStart=[-@:+!]*//p' "$u" | grep . | head -n 1); [ -n "$line" ] || break
      exe=$(printf '%s' "$line" | awk '{ print $1 }' | tr -d '"'); cwd=$(sed -n 's/^WorkingDirectory=//p' "$u" | head -n 1)
      file=$(printf '%s' "$line" | tr -d '"' | tr ' ' '\n' | sed 1d | grep -iE '\.(dll|jar|war|js|mjs|cjs|py)$' | head -n 1)
      case "$file" in ''|/*) ;; *) file="$cwd/$file" ;; esac
      case "$exe" in /usr/lib/systemd/*|/lib/systemd/*) ;; /*) say svc "$unit" "$(real "$exe")" "$file" ;; esac
      break
    done
  done | sort -u
  n=$(ls -d $AT/var/lib/docker/containers/?* $AT/var/lib/containerd/io.containerd.runtime.v2.task/*/?* 2>/dev/null | wc -l)
  i=0; while [ "$i" -lt "$n" ]; do echo inside; i=$((i + 1)); done
}
whole() {
  list | grep -v '^end$' | sed "s#$T$AT/#$T/#g"
  LEFT=$((LEFT + $(cat "$KEEP.left" 2>/dev/null | wc -l)))
  [ "$LEFT" -gt 0 ] && say cut data_disks_unread "$LEFT"
  say end
}
if [ -n "$base" ]; then whole | head -c 30000000 | gzip -9n | base64 -w 0 > "$KEEP"; elif [ -n "$locked" ]; then printf 'FDAI locked IADF\n'; fi
