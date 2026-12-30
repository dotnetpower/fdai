// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import {
  classifyVersionChange,
  compareSemver,
  filterReleasesForChannel,
  selectDefaultBootstrapRelease,
  selectDefaultUpgradeRelease,
  sortReleasesDesc,
} from "./release-order";

describe("release-order semver sorting and upgrade defaults", () => {
  it("orders semver releases descending with numeric patch comparison and stable > prerelease", () => {
    const sorted = sortReleasesDesc([
      { id: "0.5.0" },
      { id: "0.5.2" },
      { id: "0.5.10" },
      { id: "0.5.5-rc.1" },
      { id: "0.5.5" },
      { id: "0.5.4" },
    ]);
    expect(sorted.map((r) => r.id)).toEqual([
      "0.5.10",
      "0.5.5",
      "0.5.5-rc.1",
      "0.5.4",
      "0.5.2",
      "0.5.0",
    ]);
    expect(compareSemver("v0.5.5", "0.5.4")).toBeGreaterThan(0);
  });

  it("filters releases by subscription channel and skips recalled releases", () => {
    const releases = [
      { id: "0.5.0", channels: ["RELEASE_CANDIDATE"] },
      { id: "0.5.2", channels: ["RELEASE_CANDIDATE", "RELEASE"] },
      { id: "0.5.4", channels: ["RELEASE_CANDIDATE", "RELEASE"] },
      { id: "0.5.6", channels: ["RELEASE_CANDIDATE", "RELEASE"], recalled: true },
    ];
    const filtered = filterReleasesForChannel(releases, "RELEASE");
    expect(filtered.map((r) => r.id)).toEqual(["0.5.4", "0.5.2"]);
  });

  it("never picks an older RC release as default upgrade target for a RELEASE installation", () => {
    const releases = [
      { id: "0.5.0", channels: ["RELEASE_CANDIDATE"] },
      { id: "0.5.1", channels: ["RELEASE_CANDIDATE"] },
      { id: "0.5.2", channels: ["RELEASE_CANDIDATE", "RELEASE"] },
      { id: "0.5.4", channels: ["RELEASE_CANDIDATE", "RELEASE"] },
    ];
    expect(selectDefaultUpgradeRelease(releases, "RELEASE", "0.5.4")).toBe("0.5.4");

    const withNewer = [
      ...releases,
      { id: "0.5.5", channels: ["RELEASE_CANDIDATE", "RELEASE"] },
    ];
    expect(selectDefaultUpgradeRelease(withNewer, "RELEASE", "0.5.4")).toBe("0.5.5");
  });

  it("selects the newest channel release for bootstrap defaults", () => {
    const releases = [
      { id: "0.5.0", channels: ["RELEASE_CANDIDATE"] },
      { id: "0.5.4", channels: ["RELEASE_CANDIDATE", "RELEASE"] },
      { id: "0.5.5", channels: ["RELEASE_CANDIDATE", "RELEASE"] },
    ];
    expect(selectDefaultBootstrapRelease(releases, "RELEASE")).toBe("0.5.5");
  });

  it("classifies upgrade, same, downgrade, and initial transitions accurately", () => {
    expect(classifyVersionChange("0.5.4", "0.5.5")).toBe("upgrade");
    expect(classifyVersionChange("0.5.4", "0.5.4")).toBe("same");
    expect(classifyVersionChange("0.5.4", "0.5.0")).toBe("downgrade");
    expect(classifyVersionChange(null, "0.5.5")).toBe("initial");
  });
});
