// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import {
  channelSequenceTitle,
  channelStageLabel,
  orderedChannelEntries,
  releaseChannelsFor,
  sortChannels,
  visibleStandardChannels,
} from "./channels";

describe("canonical channel ordering in Lifecycle Hub UI", () => {
  it("orders DEV -> RELEASE_CANDIDATE -> RELEASE ahead of custom channels", () => {
    expect(sortChannels(["RELEASE", "BETA", "DEV", "RELEASE_CANDIDATE", "ALPHA", "DEV"])).toEqual([
      "DEV",
      "RELEASE_CANDIDATE",
      "RELEASE",
      "ALPHA",
      "BETA",
    ]);

    expect(
      orderedChannelEntries({
        RELEASE: [],
        RELEASE_CANDIDATE: ["0.5.1", "0.5.0"],
        DEV: ["0.5.0", "0.5.1"],
        CUSTOM: ["0.5.1"],
      }).map(([ch]) => ch),
    ).toEqual(["DEV", "RELEASE_CANDIDATE", "RELEASE", "CUSTOM"]);
  });

  it("exposes DEV only when key-holder mode is enabled and starts from RC for customers", () => {
    expect(visibleStandardChannels(true)).toEqual(["DEV", "RELEASE_CANDIDATE", "RELEASE"]);
    expect(visibleStandardChannels(false)).toEqual(["RELEASE_CANDIDATE", "RELEASE"]);
    expect(channelSequenceTitle(true, "ko")).toContain("DEV → RELEASE_CANDIDATE → RELEASE");
    expect(channelSequenceTitle(false, "ko")).toBe("채널 현황 (RELEASE_CANDIDATE → RELEASE)");
    expect(channelStageLabel("RELEASE_CANDIDATE", "ko", true)).toBe("2단계 · 출시 후보 (RC)");
    expect(channelStageLabel("RELEASE_CANDIDATE", "ko", false)).toBe("1단계 · 출시 후보 (RC)");
    expect(channelStageLabel("RELEASE", "ko", false)).toBe("2단계 · 정식 출시");
  });

  it("merges channels from release_details, release item, and channels map without duplicates", () => {
    const preview = {
      channels: {
        RELEASE: [],
        RELEASE_CANDIDATE: ["0.5.1", "0.5.0"],
        DEV: ["0.5.0", "0.5.1"],
      },
      release_details: {
        "0.5.1": { channels: ["RELEASE_CANDIDATE", "DEV"] },
      },
      releases: [{ id: "0.5.1", channels: ["DEV"] }],
    };
    expect(releaseChannelsFor("0.5.1", preview)).toEqual(["DEV", "RELEASE_CANDIDATE"]);
    expect(releaseChannelsFor("0.5.0", preview)).toEqual(["DEV", "RELEASE_CANDIDATE"]);
    expect(releaseChannelsFor("9.9.9", preview)).toEqual([]);
  });
});
