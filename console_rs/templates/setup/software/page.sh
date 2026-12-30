# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

KEEP=/run/fdai-software-list
size=$(stat -c %s "$KEEP" 2>/dev/null || echo 0)
printf 'FDAI %s %s ' "$PAGE" "$size"
tail -c +$(( (PAGE - 1) * 3600 + 1 )) "$KEEP" 2>/dev/null | head -c 3600
printf ' IADF\n'
[ $((PAGE * 3600)) -ge "$size" ] && rm -f "$KEEP"
true
