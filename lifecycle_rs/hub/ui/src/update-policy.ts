// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { Evaluation } from "./api";
import { isApprovalReason } from "./constraint-status";

/** What an approval of a person settles. Any other reason keeps a release out whoever approves it. */
const SETTLED_BY_APPROVAL = new Set([
  "operator_approval_required",
  "minor_or_major_approval_required",
  "outside_maintenance_window",
]);

/** The Hub lists a change of the edition behind the releases, under this prefix. */
export const EDITION_CHECK = "edition:";

export interface WaitingRelease {
  readonly release: string;
  /** A person has to approve it, or it starts on its own in the next maintenance window. */
  readonly waitsFor: "approval" | "window";
}

/** The newest release that nothing but an approval or the maintenance window keeps out. Releases come newest first. */
export function waitingRelease(evaluation: Evaluation | null): WaitingRelease | null {
  for (const { release_id, blocks } of evaluation?.checks ?? []) {
    if (release_id.startsWith(EDITION_CHECK)) continue;
    // The installation runs this release, or an update to it is on its way.
    if (blocks.length === 0) return null;
    if (blocks.every((block) => SETTLED_BY_APPROVAL.has(block.reason_code))) {
      const approval = blocks.some((block) => isApprovalReason(block.reason_code));
      return { release: release_id, waitsFor: approval ? "approval" : "window" };
    }
  }
  return null;
}
