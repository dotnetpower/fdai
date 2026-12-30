// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import {
  blockedReleaseCapabilities,
  compareChannels,
  extractReleaseStencil,
  parseReleaseManifest,
  type Catalog,
  type Release,
  type ReleaseManifest,
} from "./api";
import { compareSemVer } from "./release-lineage.model";

export type ChangeKind = "feature" | "fix" | "other";
export type ReleaseChange = { kind: ChangeKind; text: string };
export type BuildKind = "feature" | "change" | "unknown" | "rebuild" | "draft" | "stopped";
export const BUILD_KINDS: readonly BuildKind[] = ["feature", "change", "unknown", "rebuild", "draft", "stopped"];

export type Build = {
  index: number;
  release: Release;
  kind: BuildKind;
  stage: string;
  stencilId: string | null;
  publishedAt: Date | null;
  /** `null` when the signed manifest carries no change record for this release. */
  changes: ReleaseChange[] | null;
  /** Change count in the manifest; larger than `changes.length` when the titles were cut. */
  changeTotal: number;
};

/** Consecutive releases that were published on the same calendar day. */
export type BuildDay = { key: string; date: Date | null; builds: Build[] };

export function editionStage(release: Release, blocked = false): string {
  if (release.state === "recalled") return "RECALLED";
  if (blocked) return "BLOCKED";
  if (release.state === "draft") return "DRAFT";
  if (release.channels.includes("RELEASE")) return "RELEASE";
  if (release.channels.includes("RELEASE_CANDIDATE")) return "RC";
  if (release.channels.includes("DEV")) return "DEV";
  return release.channels.join(", ") || "UNASSIGNED";
}

export function describeChange(title: string): ReleaseChange {
  const match = /^([a-z]+)(?:\(([^)]*)\))?!?:\s*(.+)$/i.exec(title.trim());
  if (!match) return { kind: "other", text: title.trim() };
  const type = match[1]!.toLowerCase();
  return {
    kind: type === "feat" ? "feature" : type === "fix" ? "fix" : "other",
    text: match[2] ? `${match[2]}: ${match[3]}` : match[3]!,
  };
}

function readChanges(manifest: ReleaseManifest): { changes: ReleaseChange[]; total: number } | null {
  const record = manifest.changes;
  if (typeof record !== "object" || record === null) return null;
  const { titles, total } = record as { titles?: unknown; total?: unknown };
  if (!Array.isArray(titles)) return null;
  const changes = titles.filter((title): title is string => typeof title === "string" && title.trim() !== "")
    .map(describeChange);
  return {
    changes,
    total: typeof total === "number" && Number.isSafeInteger(total) ? Math.max(total, changes.length) : changes.length,
  };
}

export function buildReleaseMap(catalog: Catalog): Build[] {
  const sorted = [...catalog.releases].sort((a, b) => compareSemVer(a.id, b.id));
  let previousCommit: string | null = null;
  return sorted.map((release, index) => {
    let manifest: ReleaseManifest = {};
    let blocked = false;
    try {
      manifest = parseReleaseManifest(release.manifest);
      blocked = blockedReleaseCapabilities(manifest, catalog.events).length > 0;
    } catch {
      manifest = {};
    }
    const commit = typeof manifest.source_commit === "string" ? manifest.source_commit : null;
    const sameCommit = commit !== null && commit === previousCommit;
    previousCommit = commit;
    const record = readChanges(manifest) ?? (sameCommit ? { changes: [], total: 0 } : null);
    const kind: BuildKind = release.state === "recalled" || blocked ? "stopped"
      : release.state === "draft" ? "draft"
      : record === null ? "unknown"
      : record.total === 0 ? "rebuild"
      : record.changes.some((change) => change.kind === "feature") ? "feature" : "change";
    const published = release.published_at ? new Date(release.published_at) : null;
    return {
      index, release, kind,
      stage: editionStage(release, blocked),
      stencilId: extractReleaseStencil(manifest)?.stencil_id ?? null,
      publishedAt: published && !Number.isNaN(published.getTime()) ? published : null,
      changes: record?.changes ?? null,
      changeTotal: record?.total ?? 0,
    };
  });
}

/** The newest release that installations on the RELEASE channel can receive. */
export function liveBuild(builds: readonly Build[]): Build | null {
  return [...builds].reverse().find((build) => build.stage === "RELEASE") ?? null;
}

/** Releases after `live`, up to and including `last`, that a promotion of `last` would carry. */
export function buildsSince(builds: readonly Build[], live: Build | null, last: Build): Build[] {
  return builds.slice(live ? live.index + 1 : 0, last.index + 1)
    .filter((build) => build.kind !== "draft" && build.kind !== "stopped");
}

export function countChanges(builds: readonly Build[], kind: ChangeKind): number {
  return builds.reduce((sum, build) => sum + (build.changes?.filter((change) => change.kind === kind).length ?? 0), 0);
}

export function matchesBuild(build: Build, query: string): boolean {
  const search = query.trim().toLocaleLowerCase();
  if (!search) return true;
  return [
    build.release.id, build.release.label, build.stencilId ?? "", build.stage, ...build.release.channels,
    ...(build.changes ?? []).map((change) => change.text),
  ].join("\n").toLocaleLowerCase().includes(search);
}

export function groupByDay(builds: readonly Build[]): BuildDay[] {
  const days: BuildDay[] = [];
  let current: string | null = null;
  for (const build of builds) {
    const at = build.publishedAt;
    const day = at ? `${at.getFullYear()}-${at.getMonth() + 1}-${at.getDate()}` : "unpublished";
    if (day !== current) {
      // Version order is not always time order, so a day can appear twice; the first index keeps keys unique.
      days.push({ key: `${day}#${build.index}`, date: at, builds: [] });
      current = day;
    }
    days[days.length - 1]!.builds.push(build);
  }
  return days;
}

export function mapLanes(builds: readonly Build[]): string[] {
  const custom = new Set(builds.flatMap((build) => build.release.channels).filter((name) => name.startsWith("custom-")));
  return ["RELEASE", "RELEASE_CANDIDATE", ...[...custom].sort(compareChannels), "DEV"];
}

export type MapColumn = { days: BuildDay[]; builds: Build[]; open: boolean; x: number; width: number };
export type MapLayout = { columns: MapColumn[]; x: number[]; pitch: number; width: number };

const MIN_PITCH = 11;
const MAX_PITCH = 30;
const COLUMN_GAP = 10;
const MIN_OPEN_WIDTH = 64;
const FOLDED_WIDTH = 50;

/**
 * Fits every release into `width` without scrolling: the days the operator opened and then the newest
 * days show one dot per release, and the remaining days fold into a count, oldest days merging first.
 */
export function layoutReleaseMap(
  days: readonly BuildDay[], width: number, opened: readonly string[], closed: ReadonlySet<string>,
): MapLayout {
  const folded = FOLDED_WIDTH + COLUMN_GAP;
  const need = (day: BuildDay) => Math.max(MIN_OPEN_WIDTH, day.builds.length * MIN_PITCH) + COLUMN_GAP;
  const order = [...opened.flatMap((key) => days.find((day) => day.key === key) ?? []), ...[...days].reverse()]
    .filter((day, index, all) => all.indexOf(day) === index && !closed.has(day.key));
  const open = new Set<BuildDay>();
  let used = 0;
  const everythingFits = order.length === days.length
    && days.reduce((sum, day) => sum + need(day), 0) <= width + COLUMN_GAP;
  for (const day of order) {
    const rest = folded * (days.length - open.size - 1);
    const available = width + COLUMN_GAP - Math.min(rest, Math.max(2 * folded, width * 0.3));
    if (!everythingFits && open.size > 0 && used + need(day) > available) break;
    open.add(day);
    used += need(day);
  }

  const groups = days.map((day) => ({ days: [day], open: open.has(day) }));
  const foldedWidth = () => groups.filter((group) => !group.open).length * folded;
  for (let index = 0; index < groups.length - 1 && foldedWidth() + used > width + COLUMN_GAP;) {
    const [left, right] = [groups[index]!, groups[index + 1]!];
    if (left.open || right.open) index += 1;
    else groups.splice(index, 2, { days: [...left.days, ...right.days], open: false });
  }

  const openGroups = groups.filter((group) => group.open);
  const free = width - (groups.length - 1) * COLUMN_GAP - (groups.length - openGroups.length) * FOLDED_WIDTH;
  let low = 1;
  let high = MAX_PITCH;
  for (let step = 0; step < 24; step++) {
    const pitch = (low + high) / 2;
    const total = openGroups.reduce((sum, group) =>
      sum + Math.max(MIN_OPEN_WIDTH, group.days[0]!.builds.length * pitch), 0);
    if (total <= free) low = pitch;
    else high = pitch;
  }

  const x: number[] = [];
  let left = 0;
  const columns = groups.map((group) => {
    const builds = group.days.flatMap((day) => day.builds);
    const columnWidth = group.open ? Math.max(MIN_OPEN_WIDTH, builds.length * low) : FOLDED_WIDTH;
    builds.forEach((build, position) => {
      x[build.index] = group.open ? left + (position + 0.5) * low : left + columnWidth / 2;
    });
    const column: MapColumn = { ...group, builds, x: left, width: columnWidth };
    left += columnWidth + COLUMN_GAP;
    return column;
  });
  return { columns, x, pitch: low, width };
}

export type LaneMarker = {
  build: Build;
  lane: number;
  x: number;
  /** `covered`: the chip of a newer release sits on this point and counts it. */
  mark: "chip" | "dot" | "covered";
  /** Older releases of this lane that the chip stands for: folded ones and ones it would cover. */
  hidden: number;
  chipX: number;
  chipWidth: number;
};

const CHIP_PADDING = 20;
/** How far inside its chip the line of a release stays. With LINE_CLEARANCE it fits between lines MIN_PITCH apart. */
const CHIP_INSET = 4;
const CHIP_GAP = 4;
const DOT_CLEARANCE = 9;
/** A line of another release, with the small point that marks this channel on it. */
const LINE_CLEARANCE = 7;

export const chipText = (id: string, hidden: number) => `v${id}${hidden ? ` +${hidden}` : ""}`;

type Span = readonly [left: number, right: number];
const around = (x: number, clearance = DOT_CLEARANCE): Span => [x - clearance, x + clearance];

/** The left edge nearest to centred that keeps the chip on its own line and off every `blocked` span. */
function placeChip(x: number, chipWidth: number, width: number, blocked: readonly Span[]): number | null {
  const bound = (left: number) => Math.max(0, Math.min(width - chipWidth, left));
  const centred = bound(x - chipWidth / 2);
  const low = Math.min(centred, bound(x + CHIP_INSET - chipWidth));
  const high = Math.max(centred, bound(x - CHIP_INSET));
  return [centred, ...blocked.flatMap(([left, right]) => [left - chipWidth, right])]
    .filter((left) => left >= low && left <= high
      && blocked.every((span) => left + chipWidth <= span[0] || left >= span[1]))
    .sort((a, b) => Math.abs(a - centred) - Math.abs(b - centred))[0] ?? null;
}

/**
 * Where a channel lane names a release. A release is named once, on the highest channel it reached.
 * Chips slide along their own line to stay clear of other lines, dots, and chips. A release without
 * room for a chip becomes a dot, except the newest of a lane, whose chip counts the ones it covers.
 */
export function laneMarkers(
  builds: readonly Build[], lanes: readonly string[], layout: MapLayout,
  measure: (text: string) => number = (text) => text.length * 7.5,
): LaneMarker[] {
  const markers: LaneMarker[] = [];
  const chipWidth = (build: Build, hidden: number) => Math.ceil(measure(chipText(build.release.id, hidden))) + CHIP_PADDING;
  lanes.slice(0, -1).forEach((channel, lane) => {
    const named = (build: Build) => lanes.findIndex((name) => build.release.channels.includes(name)) === lane;
    const own = [...builds].reverse().filter(named).flatMap((build) => {
      const column = layout.columns.find((item) => item.builds.includes(build))!;
      if (!column.open && column.builds.some((other) => other.index > build.index && named(other))) return [];
      const hidden = column.open ? 0 : column.builds.filter((other) => other.index < build.index && named(other)).length;
      return [{ build, hidden, x: layout.x[build.index]! }];
    });
    // Releases that reached a higher channel draw their line through this lane.
    const crossing = markers.map((marker) => marker.x);
    const taken: Span[] = [];
    const covered = new Set<(typeof own)[number]>();
    own.forEach((item, position) => {
      if (covered.has(item)) return;
      const older = own.slice(position + 1);
      const lines = crossing.filter((x) => Math.abs(x - item.x) >= 1).map((x) => around(x, LINE_CLEARANCE));
      let hidden = item.hidden;
      let width = chipWidth(item.build, hidden);
      let left = placeChip(item.x, width, layout.width, [...lines, ...taken, ...older.map((other) => around(other.x))]);
      if (left === null && position === 0) {
        for (let known = -1; known !== covered.size;) {
          known = covered.size;
          hidden = item.hidden + [...covered].reduce((sum, other) => sum + 1 + other.hidden, 0);
          width = chipWidth(item.build, hidden);
          left = placeChip(item.x, width, layout.width, lines);
          if (left === null) break;
          for (const other of older) {
            const [start, end] = around(other.x);
            if (end > left && start < left + width) covered.add(other);
          }
        }
        if (left === null) covered.clear();
      }
      taken.push(left === null ? around(item.x) : [left - CHIP_GAP, left + width + CHIP_GAP]);
      markers.push(left === null
        ? { ...item, lane, mark: "dot", chipX: item.x, chipWidth: 0 }
        : { ...item, lane, mark: "chip", hidden, chipX: left + width / 2, chipWidth: width });
    });
    for (const item of covered) markers.push({ ...item, lane, mark: "covered", chipX: item.x, chipWidth: 0 });
  });
  return markers;
}
