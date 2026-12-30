// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import {
  channelBadgeTone,
  channelSequenceTitle,
  channelStageLabel,
  orderedChannelEntries,
  sortChannels,
} from "../channels";
import { tr, useHubLocale } from "../locale";

export function ChannelBadges({ channels }: { channels: readonly string[] }) {
  const ordered = sortChannels(channels);
  if (ordered.length === 0) return null;
  return (
    <span class="channel-badges">
      {ordered.map((channel) => (
        <span key={channel} class={`badge ${channelBadgeTone(channel)} channel-chip`}>
          {channel}
        </span>
      ))}
    </span>
  );
}

export function ChannelSummary({
  channels,
  selectedChannel,
  onSelectChannel,
  devChannelEnabled,
}: {
  channels: Readonly<Record<string, readonly string[]>> | undefined;
  selectedChannel?: string | null;
  onSelectChannel?: (channel: string | null) => void;
  devChannelEnabled?: boolean | undefined;
}) {
  const [locale] = useHubLocale();
  const showDev = devChannelEnabled ?? Boolean(channels && Object.prototype.hasOwnProperty.call(channels, "DEV"));
  const entries = orderedChannelEntries(channels).filter(
    ([channel]) => showDev || channel !== "DEV",
  );
  if (entries.length === 0) return null;

  return (
    <div
      class="channel-summary"
      role="region"
      aria-label={tr(locale, "Release channels", "배포 채널 목록")}
    >
      <div class="channel-summary-head">
        <span class="channel-summary-title">
          {channelSequenceTitle(showDev, locale)}
        </span>
        {onSelectChannel && selectedChannel && (
          <button
            type="button"
            class="btn channel-reset-btn"
            onClick={() => onSelectChannel(null)}
          >
            {tr(locale, "Show all channels", "전체 채널 보기")}
          </button>
        )}
      </div>
      <div class="channel-ring-grid">
        {entries.map(([channel, releaseIds]) => {
          const active = selectedChannel === channel;
          const tone = channelBadgeTone(channel);
          const countText = locale === "ko"
            ? `${releaseIds.length}개`
            : `${releaseIds.length} ${releaseIds.length === 1 ? "release" : "releases"}`;
          const inner = (
            <>
              <div class="channel-ring-top">
                <span class={`badge ${tone} channel-chip`}>{channel}</span>
                <span class="channel-ring-count">{countText}</span>
              </div>
              <div class="channel-ring-stage">{channelStageLabel(channel, locale, showDev)}</div>
              <div class="channel-ring-releases mono">
                {releaseIds.length > 0
                  ? releaseIds.join(", ")
                  : tr(locale, "No releases", "등록 없음")}
              </div>
            </>
          );
          if (onSelectChannel) {
            return (
              <button
                key={channel}
                type="button"
                class={`channel-ring-card interactive${active ? " active" : ""}`}
                aria-pressed={active}
                onClick={() => onSelectChannel(active ? null : channel)}
              >
                {inner}
              </button>
            );
          }
          return (
            <div key={channel} class="channel-ring-card">
              {inner}
            </div>
          );
        })}
      </div>
    </div>
  );
}
