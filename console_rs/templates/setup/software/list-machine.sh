# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

umask 077
KEEP=/run/fdai-software-list
rm -f "$KEEP"*
list | head -c 30000000 | gzip -9n | base64 -w 0 > "$KEEP"
