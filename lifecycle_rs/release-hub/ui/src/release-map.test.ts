// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import type { Catalog, Event, Release } from "./api";
import {
  buildReleaseMap,
  buildsSince,
  countChanges,
  describeChange,
  groupByDay,
  laneMarkers,
  layoutReleaseMap,
  liveBuild,
  mapLanes,
  matchesBuild,
} from "./release-map.model";

const DEV = ["DEV"];
const LIVE = ["DEV", "RELEASE_CANDIDATE", "RELEASE"];

function release(id: string, options: {
  channels?: string[]; state?: Release["state"]; commit?: string; titles?: string[]; total?: number; day?: number; manifest?: object;
} = {}): Release {
  const { channels = DEV, state = "published", commit = id, titles, total, day = 1, manifest } = options;
  return {
    id, state, channels, label: `Stack ${id}`,
    manifest: JSON.stringify({
      source_commit: commit, ...manifest,
      ...(titles ? { changes: { since_release: "0", since_commit: "0", total: total ?? titles.length, titles } } : {}),
    }),
    digest: "a".repeat(64), signed_payload_sha256: "b".repeat(64), signature: null, signature_status: "unsigned",
    published_at: state === "draft" ? null : new Date(2026, 11, day, 12).toISOString(), recalled_at: null,
  };
}

function catalog(releases: Release[], events: Event[] = []): Catalog {
  return {
    revision: 1, updated_at: "", expires_at: "", expired: false, key_id: "k", mode: "local-development",
    releases, channels: {}, events,
  };
}

/** `perDay[n]` releases on day n + 1, numbered 0.1.0, 0.1.1, ... */
function series(perDay: number[], channelsFor: (index: number) => string[] = () => DEV) {
  let index = 0;
  return buildReleaseMap(catalog(perDay.flatMap((count, day) => Array.from({ length: count }, () => {
    const current = index++;
    return release(`0.1.${current}`, { day: day + 1, channels: channelsFor(current) });
  }))));
}

describe("release change records", () => {
  it("splits a conventional commit title into a kind and a readable text", () => {
    expect(describeChange("feat(hub): add a map (#12)")).toEqual({ kind: "feature", text: "hub: add a map (#12)" });
    expect(describeChange("fix!: stop early")).toEqual({ kind: "fix", text: "stop early" });
    expect(describeChange("docs(x): explain")).toEqual({ kind: "other", text: "x: explain" });
    expect(describeChange("Merge something")).toEqual({ kind: "other", text: "Merge something" });
  });

  it("tells recorded, rebuilt and unrecorded releases apart", () => {
    const builds = buildReleaseMap(catalog([
      release("0.1.10", { titles: ["fix: a"] }),
      release("0.1.2", { commit: "same" }),
      release("0.1.3", { commit: "same" }),
      release("0.1.9", { titles: ["fix: b", "feat: c"], total: 9 }),
      release("0.1.11", { titles: [] }),
      release("0.1.12", { state: "draft", channels: [], titles: ["feat: d"] }),
      release("0.1.13", { state: "recalled", channels: [] }),
    ]));
    expect(builds.map((build) => [build.release.id, build.kind])).toEqual([
      ["0.1.2", "unknown"], ["0.1.3", "rebuild"], ["0.1.9", "feature"], ["0.1.10", "change"],
      ["0.1.11", "rebuild"], ["0.1.12", "draft"], ["0.1.13", "stopped"],
    ]);
    expect(builds[0]!.changes).toBeNull();
    expect(builds[2]!.changeTotal).toBe(9);
  });

  it("ignores a malformed change record or manifest instead of failing the page", () => {
    const broken = { ...release("0.1.2"), manifest: "not json" };
    const builds = buildReleaseMap(catalog([
      release("0.1.0", { manifest: { changes: "text" } }), release("0.1.1", { manifest: { changes: { titles: [1, " "], total: -4 } } }), broken,
    ]));
    expect(builds.map((build) => build.changes)).toEqual([null, [], null]);
    expect(builds.map((build) => build.changeTotal)).toEqual([0, 0, 0]);
  });

  it("marks a release with a recalled capability as stopped, so it is never the live version", () => {
    const events: Event[] = [{ revision: 1, release_id: "cap.x", action: "recall_capability", reason: "", channel: null, occurred_at: "" }];
    const builds = buildReleaseMap(catalog([
      release("0.1.0", { channels: LIVE }),
      release("0.1.1", { channels: LIVE, manifest: { capability_maximums: { "cap.x": 1 } } }),
    ], events));
    expect(builds[1]).toMatchObject({ kind: "stopped", stage: "BLOCKED" });
    expect(liveBuild(builds)?.release.id).toBe("0.1.0");
  });
});

describe("comparison with the live version", () => {
  const builds = buildReleaseMap(catalog([
    release("0.1.0", { channels: LIVE, titles: ["feat: old"] }),
    release("0.1.1", { titles: ["feat: one", "fix: two"] }),
    release("0.1.2", { state: "recalled", channels: [], titles: ["feat: withdrawn"] }),
    release("0.1.3", { titles: ["fix: three"] }),
    release("0.1.4", { titles: ["fix: later"] }),
  ]));

  it("counts only promotable releases after live and up to the selected one", () => {
    const carried = buildsSince(builds, liveBuild(builds), builds[3]!);
    expect(carried.map((build) => build.release.id)).toEqual(["0.1.1", "0.1.3"]);
    expect([countChanges(carried, "feature"), countChanges(carried, "fix")]).toEqual([1, 2]);
  });

  it("finds releases by version, channel and change text", () => {
    const found = (query: string) => builds.filter((build) => matchesBuild(build, query)).map((build) => build.release.id);
    expect(found(" THREE ")).toEqual(["0.1.3"]);
    expect(found("release_candidate")).toEqual(["0.1.0"]);
    expect(found("recalled")).toEqual(["0.1.2"]);
    expect(found("nothing like this")).toEqual([]);
    expect(found("")).toHaveLength(5);
  });
});

describe("release map layout", () => {
  const none = new Set<string>();

  it("groups consecutive releases by day with unique keys", () => {
    const builds = buildReleaseMap(catalog([
      release("0.1.0", { day: 1 }), release("0.1.1", { day: 2 }), release("0.1.2", { day: 1 }), release("0.1.3", { state: "draft", channels: [] }),
    ]));
    const days = groupByDay(builds);
    expect(days.map((day) => day.builds.length)).toEqual([1, 1, 1, 1]);
    expect(new Set(days.map((day) => day.key)).size).toBe(4);
    expect(days[3]!.date).toBeNull();
  });

  it("shows every release as a dot when they all fit", () => {
    const layout = layoutReleaseMap(groupByDay(series([14, 22, 18, 31, 7])), 1138, [], none);
    expect(layout.columns.every((column) => column.open)).toBe(true);
    expect(layout.pitch).toBeGreaterThanOrEqual(11);
  });

  it.each([[1138], [672], [326], [280]])("fits 300 releases into %i px without scrolling", (width) => {
    const builds = series([...Array.from({ length: 13 }, () => 16), 14, 22, 18, 31, 7]);
    const layout = layoutReleaseMap(groupByDay(builds), width, [], none);
    const last = layout.columns.at(-1)!;
    expect(last.open).toBe(true);
    expect(last.x + last.width).toBeLessThanOrEqual(width + 0.5);
    expect(layout.columns.flatMap((column) => column.builds)).toHaveLength(builds.length);
    expect(layout.x).toHaveLength(builds.length);
    layout.columns.slice(1).forEach((column, index) => {
      const before = layout.columns[index]!;
      expect(column.x).toBeGreaterThanOrEqual(before.x + before.width);
    });
  });

  it("opens the day the operator asks for first and keeps a closed day folded", () => {
    const days = groupByDay(series(Array.from({ length: 18 }, () => 16)));
    const opened = layoutReleaseMap(days, 700, [days[2]!.key], none);
    expect(opened.columns.find((column) => column.days.includes(days[2]!))?.open).toBe(true);
    const newest = days.at(-1)!;
    const closed = layoutReleaseMap(days, 700, [], new Set([newest.key]));
    expect(closed.columns.find((column) => column.days.includes(newest))?.open).toBe(false);
  });

  it("slides a label off the lines beside it, and counts the releases it has to cover", () => {
    const place = (channels: Record<number, string[]>) => {
      const builds = series([40], (index) => channels[index] ?? DEV);
      const days = groupByDay(builds);
      return laneMarkers(builds, mapLanes(builds), layoutReleaseMap(days, 480, [], new Set()), () => 50);
    };
    const RC = ["DEV", "RELEASE_CANDIDATE"];
    const seen = (channels: Record<number, string[]>) => place(channels)
      .map(({ build, mark, hidden, x, chipX }) => [build.index, mark, hidden, Math.round(chipX - x)]);
    // Builds are 12 px apart and a chip is 70 px wide.
    expect(seen({ 10: LIVE, 30: LIVE })).toEqual([[30, "chip", 0, 0], [10, "chip", 0, 0]]);
    // The next release is one build to the right: the candidate keeps its name, to the left of that line.
    expect(seen({ 29: RC, 30: LIVE })).toEqual([[30, "chip", 0, 0], [29, "chip", 0, -30]]);
    // Lines on both sides leave no room for a name.
    expect(seen({ 28: LIVE, 29: RC, 30: LIVE }).at(-1)).toEqual([29, "dot", 0, 0]);
    // At the right edge the newest release cannot move away, so its label counts the one below it.
    expect(seen({ 37: LIVE, 39: LIVE })).toEqual([[39, "chip", 1, -29], [37, "covered", 0, 0]]);
  });

  it("names a release once, on the highest channel it reached, and counts what a folded day hides", () => {
    const builds = series([16, 16, 16, 31], (index) =>
      index === 3 || index === 9 ? LIVE : index === 20 ? ["DEV", "RELEASE_CANDIDATE"] : index === 40 ? ["DEV", "custom-pilot"] : DEV);
    const lanes = mapLanes(builds);
    expect(lanes).toEqual(["RELEASE", "RELEASE_CANDIDATE", "custom-pilot", "DEV"]);
    const days = groupByDay(builds);
    const markers = laneMarkers(builds, lanes, layoutReleaseMap(days, 420, [], new Set([days[0]!.key])));
    expect(markers.map((marker) => [marker.build.release.id, lanes[marker.lane], marker.hidden])).toEqual([
      ["0.1.9", "RELEASE", 1], ["0.1.20", "RELEASE_CANDIDATE", 0], ["0.1.40", "custom-pilot", 0],
    ]);
  });
});
