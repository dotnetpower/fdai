// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

export interface OrderableRelease {
  readonly id: string;
  readonly channels: readonly string[];
  readonly recalled?: boolean;
}

export type VersionChangeKind = "upgrade" | "same" | "downgrade" | "initial";

export interface ParsedSemver {
  readonly major: number;
  readonly minor: number;
  readonly patch: number;
  readonly prerelease: string;
}

/**
 * Parse a semantic version string (with optional leading "v" and prerelease suffix).
 * Matches lifecycle_rs/hub/src/hub_state.rs::parse_semver semantics.
 */
export function parseSemver(raw: string | null | undefined): ParsedSemver | null {
  if (!raw) return null;
  const trimmed = raw.trim().replace(/^v/i, "");
  if (!trimmed) return null;
  const dashIdx = trimmed.indexOf("-");
  const core = dashIdx >= 0 ? trimmed.slice(0, dashIdx) : trimmed;
  const prerelease = dashIdx >= 0 ? trimmed.slice(dashIdx + 1) : "";
  const parts = core.split(".");
  if (parts.length !== 3) return null;
  const nums = parts.map((p) => (/^\d+$/.test(p) ? Number.parseInt(p, 10) : Number.NaN));
  if (nums.some((n) => !Number.isSafeInteger(n) || n < 0)) return null;
  return {
    major: nums[0]!,
    minor: nums[1]!,
    patch: nums[2]!,
    prerelease,
  };
}

/**
 * Compare two release identifiers in ascending semver order (negative if a < b, positive if a > b).
 * Mirrors Rust hub_state::compare_semver (stable > prerelease for same major.minor.patch).
 */
export function compareSemver(a: string, b: string): number {
  const pa = parseSemver(a);
  const pb = parseSemver(b);
  if (pa && pb) {
    if (pa.major !== pb.major) return pa.major - pb.major;
    if (pa.minor !== pb.minor) return pa.minor - pb.minor;
    if (pa.patch !== pb.patch) return pa.patch - pb.patch;
    const aStable = pa.prerelease.length === 0;
    const bStable = pb.prerelease.length === 0;
    if (aStable && bStable) return 0;
    if (aStable && !bStable) return 1;
    if (!aStable && bStable) return -1;
    if (pa.prerelease === pb.prerelease) return 0;
    return pa.prerelease < pb.prerelease ? -1 : 1;
  }
  if (a === b) return 0;
  return a < b ? -1 : 1;
}

/** Sort releases from newest to oldest by semver. */
export function sortReleasesDesc<T extends { readonly id: string }>(releases: readonly T[]): T[] {
  return [...releases].sort((a, b) => compareSemver(b.id, a.id));
}

/** Classify the transition from the currently installed release to the selected target release. */
export function classifyVersionChange(
  currentRelease: string | null | undefined,
  targetRelease: string | null | undefined,
): VersionChangeKind {
  const cur = currentRelease?.trim() ?? "";
  const tgt = targetRelease?.trim() ?? "";
  if (!cur || !tgt) return "initial";
  const cmp = compareSemver(tgt, cur);
  if (cmp > 0) return "upgrade";
  if (cmp < 0) return "downgrade";
  return "same";
}

/**
 * Filter non-recalled releases belonging to the target channel (falling back to all non-recalled
 * releases when the channel has no entries yet), ordered newest first.
 */
export function filterReleasesForChannel<T extends OrderableRelease>(
  releases: readonly T[],
  channel: string | null | undefined,
): T[] {
  const eligible = sortReleasesDesc(releases.filter((r) => !r.recalled));
  const ch = channel?.trim() ?? "";
  if (!ch) return eligible;
  const inChannel = eligible.filter((r) => r.channels.includes(ch));
  return inChannel.length > 0 ? inChannel : eligible;
}

/**
 * Choose the recommended default target release for an existing installation:
 * newest non-recalled release in the subscription channel strictly newer than currentRelease,
 * or the newest non-recalled release in that channel if already up to date.
 */
export function selectDefaultUpgradeRelease<T extends OrderableRelease>(
  releases: readonly T[],
  channel: string | null | undefined,
  currentRelease: string | null | undefined,
): string {
  const candidates = filterReleasesForChannel(releases, channel);
  if (candidates.length === 0) return "";
  const cur = currentRelease?.trim() ?? "";
  if (cur) {
    const newer = candidates.find((r) => compareSemver(r.id, cur) > 0);
    if (newer) return newer.id;
  }
  return candidates[0]!.id;
}

/** Choose the newest non-recalled release for a fresh bootstrap installation in the given channel. */
export function selectDefaultBootstrapRelease<T extends OrderableRelease>(
  releases: readonly T[],
  channel: string | null | undefined,
): string {
  const candidates = filterReleasesForChannel(releases, channel);
  return candidates[0]?.id ?? "";
}

export type AzureReleaseStanding = "update" | "latest" | "unverified" | "unknown";

/**
 * Where an installed release stands in its own channel. "latest" needs a version to compare with:
 * when the Release Hub shows none for the channel, the answer is "unverified", never "latest".
 */
export function azureReleaseStanding(
  current: string | null | undefined,
  latestInChannel: string | null | undefined,
): AzureReleaseStanding {
  if (!current?.trim()) return "unknown";
  if (!latestInChannel?.trim()) return "unverified";
  return compareSemver(latestInChannel, current) > 0 ? "update" : "latest";
}
