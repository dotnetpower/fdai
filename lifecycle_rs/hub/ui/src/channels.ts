// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { tr, type HubLocale } from "./locale";

export const CANONICAL_CHANNEL_ORDER = ["DEV", "RELEASE_CANDIDATE", "RELEASE"] as const;
export const CUSTOMER_CHANNEL_ORDER = ["RELEASE_CANDIDATE", "RELEASE"] as const;

export function visibleStandardChannels(devChannelEnabled: boolean): readonly string[] {
  return devChannelEnabled ? CANONICAL_CHANNEL_ORDER : CUSTOMER_CHANNEL_ORDER;
}

export function compareChannels(a: string, b: string): number {
  const ai = CANONICAL_CHANNEL_ORDER.indexOf(a as (typeof CANONICAL_CHANNEL_ORDER)[number]);
  const bi = CANONICAL_CHANNEL_ORDER.indexOf(b as (typeof CANONICAL_CHANNEL_ORDER)[number]);
  if (ai !== -1 || bi !== -1) {
    if (ai === -1) return 1;
    if (bi === -1) return -1;
    return ai - bi;
  }
  return a.localeCompare(b);
}

export function sortChannels(channels: readonly string[]): string[] {
  return [...new Set(channels)].sort(compareChannels);
}

export function orderedChannelEntries<T>(
  channels: Readonly<Record<string, T>> | undefined | null,
): [string, T][] {
  if (!channels) return [];
  return Object.entries(channels).sort(([a], [b]) => compareChannels(a, b));
}

export function releaseChannelsFor(
  releaseId: string,
  preview: {
    channels?: Readonly<Record<string, readonly string[]>>;
    release_details?: Readonly<Record<string, { channels?: readonly string[] }>>;
    releases?: readonly { id: string; channels?: readonly string[] }[];
  } | null | undefined,
): string[] {
  if (!preview) return [];
  const collected: string[] = [];
  const detailChannels = preview.release_details?.[releaseId]?.channels;
  if (Array.isArray(detailChannels)) collected.push(...detailChannels);
  const itemChannels = preview.releases?.find((r) => r.id === releaseId)?.channels;
  if (Array.isArray(itemChannels)) collected.push(...itemChannels);
  if (preview.channels) {
    for (const [channel, ids] of Object.entries(preview.channels)) {
      if (Array.isArray(ids) && ids.includes(releaseId)) collected.push(channel);
    }
  }
  return sortChannels(collected);
}

export function channelBadgeTone(channel: string): "ok" | "info" | "mute" {
  if (channel === "RELEASE") return "ok";
  if (channel === "RELEASE_CANDIDATE") return "info";
  return "mute";
}

export function channelSequenceTitle(devChannelEnabled: boolean, locale: HubLocale): string {
  if (devChannelEnabled) {
    return tr(
      locale,
      "Channels (DEV → RELEASE_CANDIDATE → RELEASE)",
      "채널 현황 (DEV → RELEASE_CANDIDATE → RELEASE)",
    );
  }
  return tr(
    locale,
    "Channels (RELEASE_CANDIDATE → RELEASE)",
    "채널 현황 (RELEASE_CANDIDATE → RELEASE)",
  );
}

export function channelStageLabel(
  channel: string,
  locale: HubLocale,
  devChannelEnabled = true,
): string {
  if (channel === "DEV") return tr(locale, "Stage 1 · Dev", "1단계 · 개발");
  if (channel === "RELEASE_CANDIDATE") {
    return devChannelEnabled
      ? tr(locale, "Stage 2 · RC", "2단계 · 출시 후보 (RC)")
      : tr(locale, "Stage 1 · RC", "1단계 · 출시 후보 (RC)");
  }
  if (channel === "RELEASE") {
    return devChannelEnabled
      ? tr(locale, "Stage 3 · Release", "3단계 · 정식 출시")
      : tr(locale, "Stage 2 · Release", "2단계 · 정식 출시");
  }
  return tr(locale, "Custom channel", "사용자 정의 채널");
}
