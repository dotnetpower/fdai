// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { JSX } from "preact";
import { useCallback, useEffect, useId, useRef, useState } from "preact/hooks";
import { recordedStateValueText } from "../components/recorded-state-text";
import { DashboardResourcePreview } from "./dashboard-v2-preview";
import { date } from "./i18n/dashboard-v2";
import {
  dashboardFallbackPresentation,
  dashboardResourceState,
  dashboardStateAxis,
  dashboardStateFact,
  STATE_STYLE,
  type DashboardLens,
  type DashboardResource,
  type DashboardSnapshot,
  type DashboardState,
} from "./dashboard-v2.model";
import "./dashboard-v2-map.css";

/** A bounded resource page and its owning snapshot; selection carries no operational authority. */
export interface DashboardResourceMapProps {
  readonly resources: readonly DashboardResource[];
  readonly snapshot: DashboardSnapshot;
  readonly lens: DashboardLens;
  readonly density: "dense" | "comfortable";
  readonly columns: number;
  readonly selectedId: string | null;
  readonly onSelect: (id: string) => void;
  readonly labels: {
    readonly resource: string;
    readonly operation: string;
    readonly provisioning: string;
    readonly serving: string;
    readonly availability: string;
    readonly observation: string;
    readonly observedAt: string;
    readonly snapshotAt: string;
    readonly missing: string;
    readonly state: (key: DashboardState) => string;
  };
}

const HEXAGON = "24,2 46,15 46,41 24,54 2,41 2,15";

function axisLabel(
  axis: ReturnType<typeof dashboardStateAxis>,
  labels: DashboardResourceMapProps["labels"],
): string {
  if (axis === "operational") return labels.operation;
  return axis === null ? labels.resource : labels[axis];
}

function axisSymbol(axis: ReturnType<typeof dashboardStateAxis>): string | null {
  if (axis === "operational") return "O";
  if (axis === "serving") return "S";
  if (axis === "availability") return "A";
  if (axis === "provisioning") return "P";
  return null;
}

function resourceTooltip(
  resource: DashboardResource,
  snapshot: DashboardSnapshot,
  labels: DashboardResourceMapProps["labels"],
) {
  const scope = [
    resource.subscriptionLabel ?? resource.subscription ?? labels.missing,
    resource.groupLabel ?? resource.group ?? labels.missing,
  ].join(" / ");
  const lenses: readonly DashboardLens[] = [
    "resource",
    "operation",
    "provisioning",
    ...(resource.states?.serving === undefined ? [] : ["serving"] as const),
    "availability",
    "observation",
  ];
  return (
    <span class="dashboard-v2-map-tooltip">
      <strong class="dashboard-v2-map-tooltip-name">{resource.name}</strong>
      <code class="dashboard-v2-map-tooltip-type">{resource.type}</code>
      <span class="dashboard-v2-map-tooltip-scope">{scope}</span>
      {snapshot.scope ? <span class="dashboard-v2-map-tooltip-scope">{snapshot.scope}</span> : null}
      <span class="dashboard-v2-map-tooltip-facts">
        {lenses.map((lens) => {
          const fact = dashboardStateFact(resource, lens);
          const axis = dashboardStateAxis(resource, lens);
          return <span class="dashboard-v2-map-tooltip-fact" key={lens}>
            <span>{labels[lens]}</span>
            <span class="dashboard-v2-map-tooltip-value">
              <span>{lens === "observation"
                ? labels.state(dashboardResourceState(resource, snapshot, lens))
                : fact === null
                ? labels.state(dashboardResourceState(resource, snapshot, lens))
                : lens === "resource"
                ? `${axisLabel(axis, labels)}: ${recordedStateValueText(fact)}`
                : recordedStateValueText(fact)}</span>
              {fact?.observed_at
                ? <time dateTime={fact.observed_at}>{date(fact.observed_at)}</time>
                : null}
              {lens === "operation" && !resource.states
                ? <code>{resource.status.trim() ? resource.status : labels.missing}</code> : null}
            </span>
          </span>;
        })}
        <span class="dashboard-v2-map-tooltip-fact">
          <span>{labels.observedAt}</span>
          {resource.observedAt
            ? <time dateTime={resource.observedAt}>{date(resource.observedAt)}</time>
            : <span>{labels.missing}</span>}
        </span>
        <span class="dashboard-v2-map-tooltip-fact">
          <span>{labels.snapshotAt}</span>
          <time dateTime={snapshot.at}>{date(snapshot.at)}</time>
        </span>
      </span>
    </span>
  );
}

/**
 * Renders only the supplied page as individually selectable resource-state glyphs.
 * Arrow keys move focus spatially; Home/End reach the page boundaries without selecting.
 * Pointer selection never programmatically moves focus or scrolls the map.
 */
export function DashboardResourceMap({
  resources, snapshot, lens, density, columns, selectedId, onSelect, labels,
}: DashboardResourceMapProps) {
  const id = useId();
  const mapRef = useRef<HTMLDivElement | null>(null);
  const [focusedId, setFocusedId] = useState<string | null>(null);
  const [preview, setPreview] = useState<{ readonly id: string; readonly anchor: HTMLButtonElement } | null>(null);
  const closePreview = useCallback(() => setPreview(null), []);
  useEffect(closePreview, [resources, snapshot, lens, density, closePreview]);
  const previewResource = resources.find((resource) => resource.id === preview?.id);
  const columnCount = Number.isSafeInteger(columns) && columns > 0 ? columns : 1;
  const tabStop = resources.find((resource) => resource.id === focusedId)?.id
    ?? resources.find((resource) => resource.id === selectedId)?.id
    ?? resources[0]?.id;

  function onKeyDown(event: JSX.TargetedKeyboardEvent<HTMLButtonElement>, index: number): void {
    let next = index;
    switch (event.key) {
      case "ArrowLeft": next = Math.max(0, index - 1); break;
      case "ArrowRight": next = Math.min(resources.length - 1, index + 1); break;
      case "ArrowUp": next = index >= columnCount ? index - columnCount : index; break;
      case "ArrowDown":
        if (Math.floor(index / columnCount) < Math.floor((resources.length - 1) / columnCount)) {
          next = Math.min(resources.length - 1, index + columnCount);
        }
        break;
      case "Home": next = 0; break;
      case "End": next = resources.length - 1; break;
      default: return;
    }
    event.preventDefault();
    if (next === index) return;
    mapRef.current?.querySelectorAll<HTMLButtonElement>(".dashboard-v2-map-cell")[next]?.focus();
  }

  return (
    <div
      ref={mapRef}
      class="dashboard-v2-map"
      role="group"
      aria-label={labels[lens]}
      data-density={density}
      style={{ "--dashboard-v2-map-columns": String(columnCount) }}
    >
      <svg class="dashboard-v2-map-definitions" aria-hidden="true" focusable="false">
        <defs>
          <pattern id={`${id}-unknown`} width="8" height="8" patternUnits="userSpaceOnUse">
            <path d="M-2 2 2-2 M0 8 8 0 M6 10 10 6" fill="none" stroke="currentColor" stroke-width="1" />
          </pattern>
          <pattern id={`${id}-na`} width="8" height="8" patternUnits="userSpaceOnUse">
            <circle cx="4" cy="4" r="1.2" fill="currentColor" />
          </pattern>
        </defs>
      </svg>
      {resources.map((resource, index) => {
        const state = dashboardResourceState(resource, snapshot, lens);
        const fact = dashboardStateFact(resource, lens);
        const axis = dashboardStateAxis(resource, lens);
        const fallback = dashboardFallbackPresentation(resource, snapshot, lens);
        const fallbackFact = fallback ? dashboardStateFact(resource, "resource") : null;
        const accessibleState = lens === "observation"
          ? labels.state(state)
          : fact === null
          ? labels.state(state)
          : recordedStateValueText(fact);
        const fallbackDetail = fallback
          ? `${labels.resource}: ${fallback.axis !== null ? `${axisLabel(fallback.axis, labels)}: ` : ""}${fallbackFact ? recordedStateValueText(fallbackFact) : labels.state(fallback.state)}`
          : null;
        const accessibleDetail = lens === "resource" && axis !== null
          ? `${axisLabel(axis, labels)}: ${accessibleState}`
          : fallbackDetail
          ? `${accessibleState} (${fallbackDetail})`
          : accessibleState;
        const style = STATE_STYLE[state];
        const cellAxisSymbol = lens === "resource"
          ? axisSymbol(axis)
          : fallback !== null
          ? (axisSymbol(fallback.axis) ?? "+")
          : null;
        const row = Math.floor(index / columnCount);
        const pattern = style.tone === "unknown" ? `${id}-unknown`
          : style.tone === "na" ? `${id}-na` : null;
        return (
          <span
            key={resource.id}
            class={`dashboard-v2-map-slot${row % 2 ? " is-offset" : ""}`}
            style={{ gridColumn: index % columnCount + 1, gridRow: row + 1 }}
          >
            <button
              type="button"
              class="dashboard-v2-map-cell"
              data-resource-id={resource.id}
              data-tone={style.tone}
              data-state={state}
              data-fallback-tone={fallback?.tone}
              data-fallback-state={fallback?.state}
              aria-label={`${resource.name}, ${resource.type}, ${labels[lens]}: ${accessibleDetail}`}
              aria-pressed={resource.id === selectedId}
              aria-describedby={preview?.id === resource.id ? `${id}-preview` : undefined}
              tabIndex={resource.id === tabStop ? 0 : -1}
              onFocus={(event) => {
                setFocusedId(resource.id);
                setPreview({ id: resource.id, anchor: event.currentTarget });
              }}
              onPointerEnter={(event) => {
                if (event.pointerType !== "touch") setPreview({ id: resource.id, anchor: event.currentTarget });
              }}
              onBlur={closePreview}
              onKeyDown={(event: JSX.TargetedKeyboardEvent<HTMLButtonElement>) => onKeyDown(event, index)}
              onClick={() => { closePreview(); onSelect(resource.id); }}
            >
              <svg viewBox="0 0 48 56" aria-hidden="true" focusable="false">
                <polygon class="dashboard-v2-map-surface" points={HEXAGON} />
                {pattern
                  ? <polygon class="dashboard-v2-map-pattern" points={HEXAGON} fill={`url(#${pattern})`} />
                  : null}
                <polygon class="dashboard-v2-map-outline" points={HEXAGON} fill="none" />
                {cellAxisSymbol
                  ? <text class="dashboard-v2-map-axis" x="10" y="14" text-anchor="middle" dominant-baseline="central">
                    {cellAxisSymbol}
                  </text>
                  : null}
                <text class="dashboard-v2-map-symbol" x="24" y="28" text-anchor="middle" dominant-baseline="central">
                  {style.symbol}
                </text>
              </svg>
              {density === "comfortable" && <span class="dashboard-v2-map-name" aria-hidden="true">{resource.name}</span>}
            </button>
          </span>
        );
      })}
      {preview && previewResource && <DashboardResourcePreview anchor={preview.anchor} id={`${id}-preview`} onClose={closePreview}>
        {resourceTooltip(previewResource, snapshot, labels)}
      </DashboardResourcePreview>}
    </div>
  );
}
