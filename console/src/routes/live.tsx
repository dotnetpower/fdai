// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useEffect, useMemo, useReducer, useRef, useState } from "preact/hooks";
import type { OperatorApiClient } from "../api";
import { loadConfig } from "../config";
import type { ConsoleDataMode } from "../console-data-mode";
import type { AgentOperationalActivityMessage } from "../agent-operational-activity";
import type { LiveStageEvent } from "../hooks/use-live-stream";
import { useLiveStream } from "../hooks/use-live-stream";
import {
  currentRoute,
  replaceRouteState,
  ROUTE_STATE_EVENT,
  routeHref,
} from "../router";
import {
  liveSelectionState,
  makeInitialState,
  POOL_SIZE,
  reducer,
  type FilterKind,
} from "./live.model";
import {
  LivePanels,
  type LiveRouteUpdate,
  type LiveViewMode,
} from "./live.panels";
import {
  LIVE_OBSERVATION_LIMIT,
  mergeLiveObservations,
  type LiveObservationLoadState,
} from "./live.observations";
import { useLiveViewModel } from "./live.view-model";
import {
  OPERATIONS_SAMPLE_LIVE_EVENTS,
  sampleLivePreviewEvents,
  OPERATIONS_SAMPLE_LIVE_VISIBLE_COUNT,
  sampleLiveObservations,
} from "./operations.sample";
import { useLiveCoverage } from "./live.coverage";
import {
  createLiveMetrics,
  LIVE_METRIC_WINDOW_MS,
  observeLiveControl,
  observeLiveSource,
  summarizeLiveMetrics,
} from "./live.metrics";
import "./live.css";

export { liveTraceHref } from "./live.ticker";

interface Props {
  readonly client: OperatorApiClient;
  readonly dataMode: ConsoleDataMode;
}

export const LIVE_BACKLOG_CAP = 1_000;
export const LIVE_FLUSH_CAP = 200;
const LIVE_FILTER_SHORTCUTS: readonly FilterKind[] = [
  "all",
  "control",
  "source",
  "hil",
  "deny",
  "failed",
  "stuck",
];

function liveFilter(value: string | null): FilterKind {
  if (
    value === "control" ||
    value === "source" ||
    value === "hil" ||
    value === "deny" ||
    value === "failed" ||
    value === "stuck"
  ) {
    return value;
  }
  return "all";
}

export function appendLiveBacklog(
  backlog: readonly LiveStageEvent[],
  event: LiveStageEvent,
  cap = LIVE_BACKLOG_CAP,
): { readonly backlog: readonly LiveStageEvent[]; readonly dropped: number } {
  if (cap <= 0) return { backlog: [], dropped: 1 };
  const appended = [...backlog, event];
  const dropped = Math.max(0, appended.length - cap);
  return { backlog: dropped > 0 ? appended.slice(dropped) : appended, dropped };
}

export function drainLiveBacklog(
  backlog: readonly LiveStageEvent[],
  cap = LIVE_FLUSH_CAP,
): { readonly drained: readonly LiveStageEvent[]; readonly remaining: readonly LiveStageEvent[] } {
  const count = Math.max(0, cap);
  return { drained: backlog.slice(0, count), remaining: backlog.slice(count) };
}

export function LiveRoute({ client, dataMode }: Props) {
  const initialRoute = currentRoute();
  const [state, dispatch] = useReducer(
    reducer,
    undefined,
    () => makeInitialState(
      dataMode === "sample" ? OPERATIONS_SAMPLE_LIVE_VISIBLE_COUNT : POOL_SIZE,
    ),
  );
  const [tickerPaused, setTickerPaused] = useState(false);
  const [sampleEpoch, setSampleEpoch] = useState(0);
  const metricsRef = useRef(createLiveMetrics());
  const metrics = useMemo(
    () => summarizeLiveMetrics(metricsRef.current, state.now),
    [state.now, sampleEpoch],
  );
  const [viewMode, setViewMode] = useState<LiveViewMode>(
    initialRoute.search.get("view") === "queue" ? "queue" : "flow",
  );
  const [frozenObserved, setFrozenObserved] = useState(0);
  const [droppedFrames, setDroppedFrames] = useState(0);
  const [cursorReset, setCursorReset] = useState(false);
  const [observations, setObservations] = useState<
    readonly AgentOperationalActivityMessage[]
  >([]);
  const [observationLoadState, setObservationLoadState] =
    useState<LiveObservationLoadState>("loading");
  const [observationError, setObservationError] = useState<string | null>(null);
  const [selectedObservationId, setSelectedObservationId] = useState<
    string | null
  >(dataMode === "live" ? initialRoute.search.get("activity") : null);
  const selectedObservationIdRef = useRef(selectedObservationId);
  const observationAvailabilityRef = useRef<"ready" | "unavailable" | null>(null);
  const pausedRef = useRef(false);
  const frozenObservedRef = useRef(0);
  const pendingEventsRef = useRef<LiveStageEvent[]>([]);
  const pendingObservationsRef = useRef<AgentOperationalActivityMessage[]>([]);
  const coverage = useLiveCoverage(client, dataMode);

  const updateRoute = ({
    eventId = state.selectedEventId,
    filter = state.filter,
    view = viewMode,
  }: LiveRouteUpdate): void => {
    dispatch({ kind: "filter", value: filter });
    setViewMode(view);
    replaceRouteState(routeHref("live", {
      params: {
        event: eventId,
        activity: eventId ? null : selectedObservationId,
        filter: filter === "all" ? null : filter,
        view: view === "flow" ? null : view,
        data: dataMode === "sample" ? "sample" : null,
      },
    }));
  };

  const selectEvent = (eventId: string | null): void => {
    dispatch({ kind: "select", event_id: eventId });
    selectedObservationIdRef.current = null;
    setSelectedObservationId(null);
    replaceRouteState(routeHref("live", {
      params: {
        event: eventId,
        activity: null,
        filter: state.filter === "all" ? null : state.filter,
        view: viewMode === "flow" ? null : viewMode,
        data: dataMode === "sample" ? "sample" : null,
      },
    }));
  };

  const selectObservation = (activityId: string | null): void => {
    dispatch({ kind: "select", event_id: null });
    selectedObservationIdRef.current = activityId;
    setSelectedObservationId(activityId);
    replaceRouteState(routeHref("live", {
      params: {
        event: null,
        activity: activityId,
        filter: state.filter === "all" ? null : state.filter,
        view: viewMode === "flow" ? null : viewMode,
        data: dataMode === "sample" ? "sample" : null,
      },
    }));
  };

  useEffect(() => {
    const sync = () => {
      const route = currentRoute();
      dispatch({
        kind: "filter",
        value: liveFilter(route.search.get("filter")),
      });
      const eventId = route.search.get("event");
      dispatch({ kind: "select", event_id: eventId });
      const activityId = dataMode === "live" && eventId === null
        ? route.search.get("activity")
        : null;
      selectedObservationIdRef.current = activityId;
      setSelectedObservationId(activityId);
      setViewMode(route.search.get("view") === "queue" ? "queue" : "flow");
    };
    sync();
    window.addEventListener("popstate", sync);
    window.addEventListener("fdai:route-changed", sync);
    window.addEventListener(ROUTE_STATE_EVENT, sync);
    return () => {
      window.removeEventListener("popstate", sync);
      window.removeEventListener("fdai:route-changed", sync);
      window.removeEventListener(ROUTE_STATE_EVENT, sync);
    };
  }, [dataMode]);

  const url = useMemo(() => {
    const config = loadConfig();
    const base = config.operatorApiBaseUrl || (typeof window !== "undefined" ? window.location.origin : "");
    return `${base.replace(/\/$/, "")}/live/stream`;
  }, []);

  const stream = useLiveStream({
    url,
    enabled: dataMode === "live",
    getAuthorizationHeader: client.authorizationHeader,
    onEvent: (event) => {
      if (event.detail?.kind === "gpu_observation") return;
      observeLiveControl(metricsRef.current, event, Date.now());
      const next = appendLiveBacklog(pendingEventsRef.current, event);
      pendingEventsRef.current = [...next.backlog];
      if (next.dropped > 0) setDroppedFrames((current) => current + next.dropped);
      if (pausedRef.current) {
        frozenObservedRef.current += 1;
      }
    },
    onActivity: (event) => {
      observeLiveSource(metricsRef.current, event, Date.now());
      observationAvailabilityRef.current = "ready";
      if (pausedRef.current) {
        pendingObservationsRef.current = [
          ...mergeLiveObservations(
            pendingObservationsRef.current,
            [event],
            LIVE_OBSERVATION_LIMIT,
          ),
        ];
        frozenObservedRef.current += 1;
        return;
      }
      setObservationLoadState("ready");
      setObservationError(null);
      setObservations((current) => mergeLiveObservations(
        current,
        [event],
        LIVE_OBSERVATION_LIMIT,
        selectedObservationIdRef.current,
      ));
    },
    onActivityStatus: (event) => {
      observationAvailabilityRef.current = event.status;
      setObservationLoadState(event.status);
      setObservationError(
        event.status === "unavailable" ? event.reason : null,
      );
    },
    onGap: (dropped) => {
      metricsRef.current.partialUntil = Date.now() + LIVE_METRIC_WINDOW_MS;
      setDroppedFrames((current) => current + dropped);
    },
    onCursorReset: () => {
      metricsRef.current.partialUntil = Date.now() + LIVE_METRIC_WINDOW_MS;
      setCursorReset(true);
    },
  });
  const status = dataMode === "sample" ? "open" : stream.status;
  const lastError = dataMode === "sample" ? null : stream.lastError;
  const streamSource = dataMode === "sample"
    ? "synthetic-dev"
    : stream.source !== "unknown"
      ? stream.source
      : observationLoadState === "ready" || state.session_total > 0
        ? "runtime-observed"
        : "unknown";
  const effectiveLastSignalAt = useMemo(() => {
    if (stream.lastSignalAt !== null) return stream.lastSignalAt;
    for (const obs of observations) {
      const ts = Date.parse(obs.observed_at);
      if (Number.isFinite(ts)) return ts;
    }
    return null;
  }, [stream.lastSignalAt, observations]);

  useEffect(() => {
    if (dataMode !== "live") return undefined;
    let cancelled = false;
    void client.listAudit({ limit: 18 }).then((page) => {
      if (cancelled || page.items.length === 0) return;
      const stages: readonly LiveStageEvent["stage"][] = [
        "ingest",
        "route",
        "verify",
        "gate",
        "execute",
        "audit",
      ];
      const nowMs = Date.now();
      const events: LiveStageEvent[] = page.items.slice(0, 18).reverse().map((item, idx) => {
        const entry = item.entry;
        const stage: LiveStageEvent["stage"] = stages[idx % stages.length]!;
        const rawTier = entry["tier"];
        const tier = rawTier === "t0" || rawTier === "t1" || rawTier === "t2"
          ? rawTier
          : idx % 3 === 0 ? "t0" : idx % 3 === 1 ? "t1" : "t2";
        const decision = typeof entry["decision"] === "string"
          ? entry["decision"]
          : (stage === "gate" ? "allow" : "observed");
        const outcome = typeof entry["outcome"] === "string" ? entry["outcome"] : "done";
        const reason = typeof entry["reason"] === "string" ? entry["reason"] : item.action_kind;
        const scope = typeof entry["vertical"] === "string" ? entry["vertical"] : "operations";
        const tsIso = new Date(nowMs - (18 - idx) * 2000).toISOString();
        return {
          event_id: item.event_id || `audit-seq-${item.seq}`,
          correlation_id: item.correlation_id ?? `audit-corr-${item.seq}`,
          stage,
          phase: outcome === "failed" ? "failed" : "done",
          source: "runtime-observed",
          ts: tsIso,
          detail: {
            mode: item.mode || "shadow",
            tier,
            decision,
            action_kind: item.action_kind,
            actor: item.actor,
            reason,
            scope,
          },
        };
      });
      events.forEach((ev) => observeLiveControl(metricsRef.current, ev, nowMs));
      dispatch({ kind: "batch", events });
    }).catch(() => undefined);
    return () => { cancelled = true; };
  }, [client, dataMode]);

  useEffect(() => {
    if (dataMode !== "live") {
      observationAvailabilityRef.current = null;
      const sampleObservations = sampleLiveObservations();
      sampleObservations.forEach((event) => observeLiveSource(metricsRef.current, event, Date.now()));
      setObservations(sampleObservations);
      setObservationLoadState("ready");
      setObservationError(null);
      return undefined;
    }
    if (stream.status === "connecting" || stream.status === "idle") {
      setObservationLoadState("loading");
      setObservationError(null);
    } else if (stream.status === "open") {
      setObservationLoadState(
        observationAvailabilityRef.current ?? "loading",
      );
    } else {
      setObservationLoadState("unavailable");
      setObservationError(stream.lastError);
    }
    return undefined;
  }, [dataMode, stream.lastError, stream.status, sampleEpoch]);

  useEffect(() => {
    if (dataMode !== "sample") return undefined;
    const sampleNow = Date.now();
    const parsedTimestamps = OPERATIONS_SAMPLE_LIVE_EVENTS
      .map((event) => Date.parse(event.ts))
      .filter(Number.isFinite);
    const lastSampleAt = parsedTimestamps.length > 0
      ? Math.max(...parsedTimestamps)
      : sampleNow;
    OPERATIONS_SAMPLE_LIVE_EVENTS.forEach((event) => {
      const parsed = Date.parse(event.ts);
      const shifted = Number.isFinite(parsed)
        ? sampleNow - (lastSampleAt - parsed) / 100
        : sampleNow;
      observeLiveControl(
        metricsRef.current,
        { ...event, ts: new Date(shifted).toISOString() },
        sampleNow,
      );
    });
    dispatch({ kind: "batch", events: sampleLivePreviewEvents() });
    dispatch({ kind: "seed-rate", now: Date.now(), per_tier_per_second: 1 });
    return undefined;
  }, [dataMode, sampleEpoch]);

  useEffect(() => {
    const handle = window.setInterval(() => {
      if (pausedRef.current) {
        setFrozenObserved(frozenObservedRef.current);
        return;
      }
      const buffer = pendingEventsRef.current;
      if (buffer.length === 0) return;
      const { drained, remaining } = drainLiveBacklog(buffer);
      pendingEventsRef.current = [...remaining];
      dispatch({ kind: "batch", events: drained });
    }, 250);
    return () => {
      window.clearInterval(handle);
      pendingEventsRef.current = [];
    };
  }, []);

  useEffect(() => {
    const handle = window.setInterval(() => {
      if (pausedRef.current) return;
      dispatch({ kind: "tick", now: Date.now() });
    }, 250);
    return () => window.clearInterval(handle);
  }, []);

  const togglePause = () => {
    if (tickerPaused) {
      pausedRef.current = false;
      setObservations((current) =>
        mergeLiveObservations(
          current,
          pendingObservationsRef.current,
          LIVE_OBSERVATION_LIMIT,
          selectedObservationIdRef.current,
        ));
      pendingObservationsRef.current = [];
      setTickerPaused(false);
    } else {
      pausedRef.current = true;
      frozenObservedRef.current = 0;
      setFrozenObserved(0);
      setTickerPaused(true);
    }
  };

  const restartSample = () => {
    if (dataMode !== "sample") throw new Error("Sample replay is unavailable in Live mode");
    pendingEventsRef.current = [];
    pendingObservationsRef.current = [];
    metricsRef.current = createLiveMetrics();
    pausedRef.current = false;
    frozenObservedRef.current = 0;
    setTickerPaused(false);
    setFrozenObserved(0);
    setDroppedFrames(0);
    selectObservation(null);
    dispatch({ kind: "reset" });
    setSampleEpoch(epoch => epoch + 1);
  };

  const selectedTile = state.selectedEventId
    ? state.tiles.find((tile) => tile?.event_id === state.selectedEventId) ?? null
    : null;
  const selectedObservation = selectedObservationId
    ? observations.find(
      (item) =>
        (item.activity_instance_id ?? item.activity_id) ===
          selectedObservationId ||
        item.activity_id === selectedObservationId,
    ) ?? null
    : null;
  const selectionState = liveSelectionState(
    state.selectedEventId,
    selectedTile,
    state.session_total,
  );
  const view = useLiveViewModel(
    state,
    metrics,
    status,
    streamSource,
    selectedTile,
    droppedFrames,
    observations,
  );

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null;
      const tag = target?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || target?.isContentEditable) return;
      if (target?.closest('[role="dialog"]:not(.live-workspace)')) return;
      if (
        event.key === "Escape" &&
        (state.selectedEventId || selectedObservationId)
      ) {
        if (selectedObservationId) selectObservation(null);
        else selectEvent(null);
        event.preventDefault();
        return;
      }
      if (event.key === "p" || event.key === "P") {
        togglePause();
        event.preventDefault();
        return;
      }
      const index = ["1", "2", "3", "4", "5", "6", "7"].indexOf(event.key);
      if (index >= 0) {
        const value = LIVE_FILTER_SHORTCUTS[index];
        if (value !== undefined) {
          updateRoute({ filter: value });
          event.preventDefault();
        }
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [
    state.selectedEventId,
    selectedObservationId,
    state.filter,
    tickerPaused,
    state.session_total,
    viewMode,
  ]);

  return (
    <LivePanels
      state={state}
      view={view}
      status={status}
      lastSignalAt={effectiveLastSignalAt}
      lastError={lastError}
      streamSource={streamSource}
      tickerPaused={tickerPaused}
      restartSample={dataMode === "sample" ? restartSample : undefined}
      frozenObserved={frozenObserved}
      droppedFrames={droppedFrames}
      cursorReset={cursorReset}
      observations={observations}
      observationLoadState={observationLoadState}
      observationStreamStatus={status}
      observationStreamSource={streamSource}
      observationError={observationError}
      coverage={coverage}
      viewMode={viewMode}
      selectionState={selectionState}
      selectedTile={selectedTile}
      selectedObservationId={selectedObservationId}
      selectedObservation={selectedObservation}
      togglePause={togglePause}
      updateRoute={updateRoute}
      selectEvent={selectEvent}
      selectObservation={selectObservation}
    />
  );
}
