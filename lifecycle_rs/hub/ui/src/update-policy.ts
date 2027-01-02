// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { Evaluation } from "./api";

/** What an approval of a person settles. Any other reason keeps a release out whoever approves it. */
const SETTLED_BY_APPROVAL = new Set([
  "operator_approval_required",
  "minor_or_major_approval_required",
  "outside_maintenance_window",
]);

/** The newest release that only waits for an approval. Releases come newest first. */
export function releaseAwaitingApproval(evaluation: Evaluation | null): string | null {
  for (const { release_id, blocks } of evaluation?.checks ?? []) {
    // The installation runs this release, or an update to it is on its way.
    if (blocks.length === 0) return null;
    if (blocks.every((block) => SETTLED_BY_APPROVAL.has(block.reason_code))) return release_id;
  }
  return null;
}
