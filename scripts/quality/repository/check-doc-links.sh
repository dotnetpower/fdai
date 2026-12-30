#!/usr/bin/env bash
#
# check-doc-links.sh - guard against broken Markdown links.
#
# Runs the two link checks of fdai-xtask over every Markdown file that is tracked or that Git
# would add:
#   - check-doc-links: the file of every relative link exists. A git-ignored target passes,
#     because a document may name a local-only file such as one under docs/internals/.
#   - check-doc-anchors: the #section of every link to a Markdown file exists.
#
# Absolute URLs, code examples, and HTML comments are not checked. The pre-push gate and CI run
# the same two checks through `fdai-xtask pre-push`.
#
# Exit codes: 0 on clean, 1 on any broken link or section.

# Copyright (c) 2026 FDAI contributors
# SPDX-License-Identifier: BUSL-1.1

set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

if [ -n "${FDAI_XTASK_BIN:-}" ] && [ -x "${FDAI_XTASK_BIN}" ]; then
  xtask=("${FDAI_XTASK_BIN}")
else
  xtask=(cargo run --offline -q -p fdai-xtask --)
fi

status=0
for check in check-doc-links check-doc-anchors; do
  "${xtask[@]}" "$check" || status=1
done
exit "$status"
