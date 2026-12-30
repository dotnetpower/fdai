// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { AzureDirectUpdateRequest } from "../api";

/** The Dry-Run that the operator started, so a live run can apply exactly that request. */
export interface ReviewedDryRun {
  jobId: string;
  request: AzureDirectUpdateRequest;
}

const KEY = "fdai.hub.reviewed-update";

function storage(): Storage | null {
  try {
    return window.sessionStorage;
  } catch {
    return null; // blocked by the browser: a reload then needs a new Dry-Run, as before
  }
}

/** Keeps the reviewed Dry-Run for this browser tab, or forgets it. */
export function storeReviewed(reviewed: ReviewedDryRun | null, store: Pick<Storage, "setItem" | "removeItem"> | null = storage()): void {
  try {
    if (reviewed) store?.setItem(KEY, JSON.stringify(reviewed));
    else store?.removeItem(KEY);
  } catch {
    // A full or blocked storage never stops an update.
  }
}

/** The reviewed Dry-Run of this tab, only when the Hub still holds that same job. */
export function restoreReviewed(jobId: string, store: Pick<Storage, "getItem"> | null = storage()): ReviewedDryRun | null {
  try {
    const saved = JSON.parse(store?.getItem(KEY) ?? "null") as ReviewedDryRun | null;
    return saved && saved.jobId === jobId && typeof saved.request?.resource_group === "string" ? saved : null;
  } catch {
    return null;
  }
}
