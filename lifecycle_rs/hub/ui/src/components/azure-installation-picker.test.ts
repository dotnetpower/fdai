// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import type { AzureDirectInstallation } from "../api";
import { describeAzureSearch, matchesFilter, orderForUpdate } from "./azure-installation-picker";
import { findInstallation } from "./azure-direct-update-panel";

function item(resource_group: string, current_release: string | null, subscription_id = "sub-1"): AzureDirectInstallation {
  return {
    resource_group, current_release, subscription_id, region: "koreacentral", runtime: "aca",
    channel: "RELEASE", lifecycle_agent_detected: false, source: "discovered", last_seen_at: "",
  };
}

describe("AzureInstallationPicker helpers", () => {
  it("lists what an update changes first and the newest version last", () => {
    const ordered = orderForUpdate(
      [item("a-newest", "0.6.4"), item("b-unknown", null), item("d-old", "0.5.1"), item("c-old", "0.6.3")],
      "0.6.4",
    );
    expect(ordered.map((entry) => entry.resource_group)).toEqual(["c-old", "d-old", "b-unknown", "a-newest"]);
  });

  it("matches every word against name, region, runtime, and version", () => {
    expect(matchesFilter(item("rg-prod", "0.6.3"), "PROD korea")).toBe(true);
    expect(matchesFilter(item("rg-prod", "0.6.3"), "prod 0.7")).toBe(false);
    expect(matchesFilter(item("rg-prod", null), " ")).toBe(true);
  });

  it("tells an empty subscription apart from a search that failed", () => {
    expect(describeAzureSearch({ phase: "done", found: 0, partial: false }, 0, 0, "ko")).toContain("찾지 못했습니다");
    expect(describeAzureSearch({ phase: "failed", signedOut: true, detail: "" }, 0, 0, "ko")).toContain("az login");
    expect(describeAzureSearch({ phase: "done", found: 3, partial: true }, 3, 2, "en")).toContain("could not be read");
    expect(describeAzureSearch({ phase: "idle" }, 0, 0, "en")).toBe("");
  });

  it("keeps the same resource group name in two subscriptions apart", () => {
    const items = [item("rg-a", "0.6.3", "sub-1"), item("rg-a", "0.6.4", "sub-2")];
    expect(findInstallation(items, "RG-A", "sub-2")?.current_release).toBe("0.6.4");
    expect(findInstallation(items, "rg-a", "")?.subscription_id).toBe("sub-1");
    expect(findInstallation(items, "rg-a", "sub-3")).toBeNull();
    expect(findInstallation(items, " ", "")).toBeNull();
  });
});
