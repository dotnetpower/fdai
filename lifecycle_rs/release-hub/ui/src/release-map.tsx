// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "preact/hooks";
import {
  buildsSince,
  chipText,
  laneMarkers,
  layoutReleaseMap,
  mapLanes,
  type Build,
  type BuildDay,
  type BuildKind,
} from "./release-map.model";

type Locale = "en" | "ko";
type Translate = (en: string, ko: string) => string;

const LANE_HEIGHT = 38;
const BUILD_LANE_HEIGHT = 58;
const AXIS_HEIGHT = 34;

export function laneName(channel: string): string {
  return channel === "RELEASE_CANDIDATE" ? "RC" : channel;
}

/** Channel tone shared by tags and lane markers. */
export function stageTone(stage: string): string {
  return stage === "RELEASE" ? "is-release" : stage === "RC" ? "is-rc"
    : stage === "RECALLED" || stage === "BLOCKED" ? "is-stopped" : "";
}

export function formatDay(date: Date | null, locale: Locale): string {
  if (!date) return locale === "ko" ? "미발행" : "Unpublished";
  return new Intl.DateTimeFormat(locale === "ko" ? "ko-KR" : "en-US", { month: locale === "ko" ? "long" : "short", day: "numeric" }).format(date);
}

export function formatTime(date: Date | null, locale: Locale): string {
  return date
    ? new Intl.DateTimeFormat(locale === "ko" ? "ko-KR" : "en-US", { hour: "2-digit", minute: "2-digit", hourCycle: "h23" }).format(date)
    : "-";
}

const shortDay = (date: Date | null, locale: Locale) => date ? `${date.getMonth() + 1}.${date.getDate()}` : formatDay(null, locale);

/** What a build row or tooltip says when there is no change title to show. */
export function emptyChangeText(build: Build, t: Translate): string {
  return build.kind === "rebuild"
    ? t("Built again from the same commit", "같은 커밋으로 다시 빌드")
    : build.release.label || t("No change record", "변경 기록 없음");
}

export function ReleaseMap({ builds, days, live, selected, focusOnOpen, visible, locale, onSelect }: {
  builds: readonly Build[];
  days: readonly BuildDay[];
  live: Build | null;
  selected: Build;
  /** Moves focus to the selected release, for a return from its detail page. */
  focusOnOpen: boolean;
  visible: (build: Build) => boolean;
  locale: Locale;
  onSelect: (build: Build) => void;
}) {
  const t: Translate = (en, ko) => locale === "ko" ? ko : en;
  const plot = useRef<HTMLDivElement>(null);
  const wantsFocus = useRef<string | null>(focusOnOpen ? "build" : null);
  const [width, setWidth] = useState(0);
  const [opened, setOpened] = useState<readonly string[]>([]);
  const [closed, setClosed] = useState<ReadonlySet<string>>(new Set());
  const [hovered, setHovered] = useState<number | null>(null);

  useLayoutEffect(() => {
    const element = plot.current;
    if (!element) return;
    const measure = () => setWidth(element.clientWidth);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  const layout = useMemo(() => {
    const first = layoutReleaseMap(days, width, opened, closed);
    if (first.columns.some((column) => column.open && column.builds.includes(selected))) return first;
    // The selected release always has its own dot, also when its day would fold.
    const key = days.find((day) => day.builds.includes(selected))?.key;
    if (key === undefined || closed.has(key)) return first;
    return layoutReleaseMap(days, width, [key, ...opened.filter((item) => item !== key)], closed);
  }, [days, width, opened, closed, selected]);
  const lanes = useMemo(() => mapLanes(builds), [builds]);
  const markers = useMemo(() => {
    const context = document.createElement("canvas").getContext("2d");
    if (!context || !plot.current) return laneMarkers(builds, lanes, layout);
    context.font = `650 12px ${getComputedStyle(plot.current).fontFamily}`;
    // Chips use tabular digits, which are as wide as the widest digit.
    return laneMarkers(builds, lanes, layout, (text) => context.measureText(text.replace(/\d/g, "0")).width);
  }, [builds, lanes, layout]);

  const dayOf = (build: Build) => days.find((day) => day.builds.includes(build))!.key;
  function open(key: string) {
    setOpened((items) => [key, ...items.filter((item) => item !== key)]);
    setClosed((items) => new Set([...items].filter((item) => item !== key)));
  }
  function close(key: string) {
    if (layout.columns.filter((column) => column.open).length < 2) return;
    wantsFocus.current = key;
    setOpened((items) => items.filter((item) => item !== key));
    setClosed((items) => new Set([...items, key]));
  }
  function select(build: Build) {
    wantsFocus.current = "build";
    setHovered(null);
    if (closed.has(dayOf(build))) open(dayOf(build));
    onSelect(build);
  }

  useEffect(() => {
    if (wantsFocus.current === null || width === 0) return;
    const target = wantsFocus.current === "build"
      ? plot.current?.querySelector<HTMLElement>('.rh-map-build[aria-pressed="true"]')
      : [...plot.current?.querySelectorAll<HTMLElement>("[data-days]") ?? []]
        .find((element) => element.dataset.days!.split(" ").includes(wantsFocus.current!));
    if (!target) return;
    wantsFocus.current = null;
    target.focus();
  });

  function navigate(event: KeyboardEvent) {
    const next = event.key === "Home" ? 0
      : event.key === "End" ? builds.length - 1
      : event.key === "ArrowRight" || event.key === "ArrowDown" ? selected.index + 1
      : event.key === "ArrowLeft" || event.key === "ArrowUp" ? selected.index - 1 : null;
    if (next === null) return;
    event.preventDefault();
    select(builds[Math.max(0, Math.min(builds.length - 1, next))]!);
  }

  const buildTop = (lanes.length - 1) * LANE_HEIGHT;
  const height = buildTop + BUILD_LANE_HEIGHT + AXIS_HEIGHT;
  const dotY = buildTop + 32;
  const laneY = (lane: number) => lane * LANE_HEIGHT + LANE_HEIGHT / 2;
  const pending = live ? buildsSince(builds, live, builds[builds.length - 1]!).length : 0;
  const liveColumn = live ? layout.columns.find((column) => column.builds.includes(live)) : undefined;
  const boundary = live && liveColumn
    ? liveColumn.open ? layout.x[live.index]! + layout.pitch / 2 : liveColumn.x + liveColumn.width + 5 : null;
  const liveChip = markers.find((marker) => marker.lane === 0 && marker.mark === "chip");
  // The note on waiting releases starts after the chip of the live release, wherever that chip had room.
  const noteLeft = boundary === null || !liveChip ? 48 : Math.max(48, liveChip.chipX + liveChip.chipWidth / 2 - boundary + 12);
  const selectedColumn = layout.columns.find((column) => column.open && column.builds.includes(selected));
  const hover = hovered === null ? null : builds[hovered] ?? null;
  const hoverHalf = Math.min(165, width / 2);

  return <div class="rh-map">
    <div class="rh-map-lanes" aria-hidden="true" style={{ height }}>
      {lanes.map((channel, lane) => <span key={channel} class={`rh-map-tag ${stageTone(laneName(channel))}`}
        style={{ top: lane === lanes.length - 1 ? dotY : laneY(lane) }}>{laneName(channel).replace(/^custom-/, "")}</span>)}
    </div>
    <div class="rh-map-plot" ref={plot} style={{ height }} role="group"
      aria-label={t("Release lineage graph (use the arrow keys to move between releases)", "릴리스 계통 그래프 (화살표 키로 릴리스 이동)")}
      onMouseLeave={() => setHovered(null)}>
      {width > 0 && <>
        {boundary !== null && pending > 0 && <div class="rh-map-pending" style={{ left: boundary, height: buildTop + BUILD_LANE_HEIGHT }}>
          {width - boundary > noteLeft + 210 && <span style={{ left: noteLeft }}>{t(`${pending} releases not promoted yet`, `아직 다음 단계로 전환하지 않은 빌드 ${pending}개`)}</span>}
        </div>}
        <svg width={width} height={height} aria-hidden="true">
          {lanes.map((channel, lane) => {
            const y = lane === lanes.length - 1 ? dotY : laneY(lane);
            return <line key={channel} class="rh-map-rail" x1={0} x2={lane === 0 && boundary !== null ? boundary : width} y1={y} y2={y} />;
          })}
          {markers.map(({ build, lane, x }) => {
            const column = layout.columns.find((item) => item.builds.includes(build))!;
            const tone = stageTone(laneName(lanes[lane]!));
            return <g key={build.release.id} class={tone}>
              <line x1={x} x2={x} y1={laneY(lane)} y2={column.open ? dotY - 6 : dotY - 15} />
              {lanes.slice(lane + 1, -1).map((channel, offset) => build.release.channels.includes(channel)
                && <circle key={channel} class={stageTone(laneName(channel))} cx={x} cy={laneY(lane + 1 + offset)} r="4.5" />)}
            </g>;
          })}
        </svg>
        {markers.filter(({ mark }) => mark !== "covered").map(({ build, lane, mark, hidden, chipX, chipWidth }) => <button key={build.release.id} type="button" tabIndex={-1}
          class={`rh-map-chip ${stageTone(laneName(lanes[lane]!))}${mark === "dot" ? " is-mini" : ""}`}
          style={{ left: chipX, top: laneY(lane), ...(mark === "chip" ? { width: chipWidth } : {}) }} title={chipText(build.release.id, hidden)}
          aria-label={`${laneName(lanes[lane]!)} v${build.release.id}${hidden ? t(`, ${hidden} more on these days`, `, 같은 기간에 ${hidden}개 더`) : ""}`}
          onClick={() => select(build)}>{mark === "chip" ? chipText(build.release.id, hidden) : ""}</button>)}
        {layout.columns.map((column) => {
          const [first, last] = [column.days[0]!, column.days[column.days.length - 1]!];
          const keys = column.days.map((day) => day.key).join(" ");
          if (!column.open) {
            const range = first === last ? formatDay(first.date, locale) : `${formatDay(first.date, locale)} ~ ${formatDay(last.date, locale)}`;
            const shown = column.builds.filter(visible).length;
            return <div key={keys}>
              <button type="button" class="rh-map-fold" data-days={keys} style={{ left: column.x, width: column.width, top: dotY - 15 }}
                aria-expanded={false} aria-label={t(`Show ${shown} releases from ${range}`, `${range} 빌드 ${shown}개 펼치기`)}
                onClick={() => { wantsFocus.current = last.key; open(last.key); }}>{shown}</button>
              <span class="rh-map-day is-folded" aria-hidden="true" style={{ left: column.x - 4, width: column.width + 8, top: buildTop + BUILD_LANE_HEIGHT + 6 }}>
                {first === last ? shortDay(first.date, locale) : `${shortDay(first.date, locale)}~${last.date && first.date?.getMonth() === last.date.getMonth() ? last.date.getDate() : shortDay(last.date, locale)}`}
              </span>
            </div>;
          }
          return <div key={keys}>
            {column.builds.map((build) => <button key={build.release.id} type="button"
              class={`rh-map-build is-${build.kind}${visible(build) ? "" : " is-dimmed"}`}
              style={{ left: layout.x[build.index]! - layout.pitch / 2, width: layout.pitch, top: buildTop, height: BUILD_LANE_HEIGHT }}
              tabIndex={build === selected ? 0 : -1} aria-pressed={build === selected}
              aria-label={`${t("Release", "릴리스")} ${build.release.id}, ${build.stage}, ${formatDay(build.publishedAt, locale)} ${formatTime(build.publishedAt, locale)}`}
              onMouseEnter={() => setHovered(build.index)} onKeyDown={navigate} onClick={() => select(build)}><i /></button>)}
            <button type="button" class="rh-map-day" data-days={keys} aria-expanded={true}
              style={{ left: column.x, width: column.width, top: buildTop + BUILD_LANE_HEIGHT + 6 }}
              aria-label={t(`Fold ${formatDay(first.date, locale)}, ${column.builds.length} releases`, `${formatDay(first.date, locale)} 빌드 ${column.builds.length}개 접기`)}
              onClick={() => close(first.key)}>
              {column.width > 108 ? formatDay(first.date, locale) : shortDay(first.date, locale)}<em>{column.builds.length}</em>
            </button>
          </div>;
        })}
        {selectedColumn && <span class="rh-map-selected" aria-hidden="true"
          style={{ left: Math.max(selectedColumn.x + 26, Math.min(selectedColumn.x + selectedColumn.width - 26, layout.x[selected.index]!)), top: dotY + 12 }}>v{selected.release.id}</span>}
        {hover && <div class="rh-map-tip" aria-hidden="true"
          style={{ left: Math.max(hoverHalf, Math.min(width - hoverHalf, layout.x[hover.index]!)), bottom: height - buildTop + 2 }}>
          <strong>v{hover.release.id}</strong> · {formatDay(hover.publishedAt, locale)} {formatTime(hover.publishedAt, locale)}<br />
          {hover.changes?.[0]?.text ?? emptyChangeText(hover, t)}
          {hover.changeTotal > 1 && t(` and ${hover.changeTotal - 1} more`, ` 외 ${hover.changeTotal - 1}건`)}
        </div>}
      </>}
    </div>
  </div>;
}

const KIND_TEXT: Record<BuildKind, [string, string]> = {
  feature: ["With a new feature", "기능이 들어간 빌드"],
  change: ["Fixes and other", "수정 · 기타"],
  unknown: ["No change record", "변경 기록 없음"],
  rebuild: ["Same commit again", "같은 커밋으로 다시 빌드"],
  draft: ["Draft", "초안"],
  stopped: ["Recalled or blocked", "회수 · 차단"],
};

/** Legend that also filters: turning a kind off fades its dots and removes its rows. */
export function ReleaseKindFilter({ kinds, hidden, locale, onToggle }: {
  kinds: readonly { kind: BuildKind; count: number }[]; hidden: ReadonlySet<BuildKind>; locale: Locale;
  onToggle: (kind: BuildKind) => void;
}) {
  return <div class="rh-map-kinds" role="group" aria-label={locale === "ko" ? "빌드 종류 거르기" : "Filter by release kind"}>
    {kinds.map(({ kind, count }) => <button key={kind} type="button" class={`rh-map-kind is-${kind}`}
      aria-pressed={!hidden.has(kind)} onClick={() => onToggle(kind)}>
      <i aria-hidden="true" />{KIND_TEXT[kind][locale === "ko" ? 1 : 0]} <span>{count}</span>
    </button>)}
  </div>;
}
