// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import { restoreReviewed, storeReviewed } from "./azure-update-reviewed";

function memory() {
  const data = new Map<string, string>();
  return {
    getItem: (k: string) => data.get(k) ?? null,
    setItem: (k: string, v: string) => void data.set(k, v),
    removeItem: (k: string) => void data.delete(k),
  };
}

describe("reviewed Dry-Run of a tab", () => {
  const reviewed = { jobId: "azupd-1", request: { resource_group: "rg-demo", dry_run: true } };

  it("comes back after a reload only for the same job", () => {
    const store = memory();
    storeReviewed(reviewed, store);
    expect(restoreReviewed("azupd-1", store)).toEqual(reviewed);
    expect(restoreReviewed("azupd-2", store)).toBeNull();
    storeReviewed(null, store);
    expect(restoreReviewed("azupd-1", store)).toBeNull();
  });

  it("ignores broken or blocked storage", () => {
    const store = memory();
    store.setItem("fdai.hub.reviewed-update", "{");
    expect(restoreReviewed("azupd-1", store)).toBeNull();
    expect(restoreReviewed("azupd-1", null)).toBeNull();
  });
});
