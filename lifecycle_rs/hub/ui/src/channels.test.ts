import { describe, expect, it } from "vitest";
import { orderedChannelEntries, releaseChannelsFor, sortChannels } from "./channels";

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
