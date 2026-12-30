// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { useEffect, useMemo, useRef, useState } from "preact/hooks";
import { isOptionalOperatorApiUnavailable, type OperatorApiClient } from "../api";
import { AsyncBoundary, EmptyState, PageHeader, type AsyncState } from "../components/ui";
import { SearchInput, SelectField } from "../components/form-controls";
import { SearchableSelect, type SearchableSelectOption } from "../components/searchable-select";
import { RecordedStateFacts } from "../components/recorded-state-facts";
import { recordedStateValueText } from "../components/recorded-state-text";
import { usePublishViewContext } from "../deck/context";
import { composeGlossary, TERMS } from "../deck/glossary";
import {
  currentRoute,
  replaceRouteState,
  ROUTE_STATE_EVENT,
  routeHref,
} from "../router";
import { DashboardResourceMap } from "./dashboard-v2-map";
import {
  dashboardAttentionHighlights, dashboardCounts, dashboardFallbackPresentation, dashboardLegendEntries, dashboardLens, dashboardMapColumns, dashboardResourceState, dashboardScope, dashboardServingRecordedCount, dashboardStateAxis, dashboardStateMatchesFilter, dashboardStatusFilter, dashboardTypeKeywords, dashboardTypeLabel, dashboardUnknownCounts, dashboardUnknownReason,
  EMPTY_DASHBOARD_FILTERS, STATE_STYLE, dashboardStateFact,
  type DashboardFilters, type DashboardLens, type DashboardResource, type DashboardSnapshot, type DashboardState, type DashboardView,
} from "./dashboard-v2.model";
import { date, number, t } from "./i18n/dashboard-v2";
import { DashboardRecoveryTimeoutError, loadDashboardRecordedStates } from "./dashboard-v2.loading";
import {
  installOntologyInstanceRefresh,
  type OntologyInstanceRefreshTrigger,
} from "./ontology-instance-refresh";
import { useOntologyInvalidationStream } from "./use-ontology-invalidation-stream";
import { isRecordedStateReleaseMismatch } from "../recorded-resource-state";
import "./dashboard-v2.css";

export const DASHBOARD_V2_REFRESH_INTERVAL_MS = 300_000;

/** Additive read-only resource view; refresh replaces the entire projection, never merges generations. */
export default function DashboardV2Route({ client }: { readonly client: OperatorApiClient }) {
  const [state, setState] = useState<AsyncState<DashboardSnapshot>>({ status: "loading" });
  const [refreshDelayed, setRefreshDelayed] = useState(false);
  const [refreshInFlight, setRefreshInFlight] = useState(false);
  const [recoveryState, setRecoveryState] = useState<"synchronizing" | "exhausted" | "deployment-required" | null>(null);
  const readyClientRef = useRef<OperatorApiClient | null>(null);
  const [revision, setRevision] = useState(0);
  const visibleState: AsyncState<DashboardSnapshot> = state.status === "ready" && readyClientRef.current !== client
    ? { status: "loading" } : state;
  const streamSnapshot = visibleState.status === "ready" ? visibleState.data : null;
  useOntologyInvalidationStream({
    url: `${client.operatorApiBaseUrl.replace(/\/$/, "")}/ontology/instances/stream`,
    enabled: streamSnapshot !== null,
    initialLastEventId: streamSnapshot?.invalidationWatermark == null
      ? null
      : String(streamSnapshot.invalidationWatermark),
    getAuthorizationHeader: client.authorizationHeader,
    onEvent: () => window.dispatchEvent(new Event("fdai:ontology-invalidated")),
    reloadSnapshot: async (isCurrent) => {
      const snapshot = await loadDashboardRecordedStates(client, () => !isCurrent());
      if (!isCurrent()) return;
      if (!snapshot) throw new Error("Ontology snapshot recovery is unavailable");
      readyClientRef.current = client;
      setState({ status: "ready", data: snapshot });
    },
  });
  useEffect(() => {
    let cancelled = false;
    let automaticRecoveryStopped = false;
    const refresh = async (trigger: OntologyInstanceRefreshTrigger) => {
      if (automaticRecoveryStopped && trigger !== "initial") return;
      const canRetain = readyClientRef.current === client;
      const retainingForManualRefresh = canRetain;
      if (retainingForManualRefresh) setRefreshInFlight(true);
      setRecoveryState(null);
      if (trigger === "initial" && !canRetain) setState({ status: "loading" });
      try {
        const snapshot = await loadDashboardRecordedStates(client, () => cancelled, undefined, {
          recover: true,
          onRecovery: () => {
            if (cancelled) return;
            setRecoveryState("synchronizing");
            if (canRetain) setRefreshDelayed(true);
          },
        });
        if (!cancelled && snapshot) {
          readyClientRef.current = client;
          setRefreshDelayed(false);
          setRecoveryState(null);
          setState({ status: "ready", data: snapshot });
        }
      } catch (error: unknown) {
        if (cancelled) return;
        if (error instanceof DashboardRecoveryTimeoutError || isRecordedStateReleaseMismatch(error)) {
          automaticRecoveryStopped = true;
          const releaseMismatch = isRecordedStateReleaseMismatch(error);
          setRecoveryState(releaseMismatch ? "deployment-required" : "exhausted");
          setRefreshDelayed(canRetain);
          if (!canRetain) setState({ status: "unavailable", message: t(releaseMismatch ? "releaseMismatch" : "recoveryExhausted") });
          return;
        }
        readyClientRef.current = null;
        setRecoveryState(null);
        setRefreshDelayed(false);
        setState(isOptionalOperatorApiUnavailable(error)
          ? { status: "unavailable", message: t("unavailable") }
          : { status: "error", message: error instanceof Error ? error.message : String(error) });
      } finally {
        if (!cancelled && retainingForManualRefresh) setRefreshInFlight(false);
      }
    };
    const stopRefresh = installOntologyInstanceRefresh(refresh, undefined, {
      intervalMs: DASHBOARD_V2_REFRESH_INTERVAL_MS,
    });
    return () => { cancelled = true; stopRefresh(); };
  }, [client, revision]);
  return <div class="stack dashboard-v2-page">
    <PageHeader title={t("title")} subtitle={t("subtitle")} actions={<>
      <a class="cs-control-button" href={dashboardOriginalHref()}>{t("original")}</a>
      <button type="button" class="cs-control-button" onClick={() => setRevision((value) => value + 1)} disabled={state.status === "loading" || refreshInFlight}>{t("refresh")}</button>
    </>} />
    {refreshInFlight && !refreshDelayed && <p class="dv2-notice" role="status">{t("refreshing")}</p>}
    {refreshDelayed && visibleState.status === "ready" && <p class="dv2-notice" role="status">{t("refreshDelayed")}</p>}
    {(recoveryState === "exhausted" || recoveryState === "deployment-required") && <p class="dv2-notice" role="status">
      {visibleState.status === "ready" && t(recoveryState === "deployment-required" ? "releaseMismatch" : "recoveryExhausted")}
      {" "}<a href={routeHref("settings-diagnostics")}>{t("diagnostics")}</a>
    </p>}
    {visibleState.status !== "ready" && <DashboardPendingContext status={recoveryState ?? visibleState.status} />}
    {visibleState.status === "loading" && recoveryState === "synchronizing" && <p class="dv2-notice">{t("synchronizingDetail")}</p>}
    <AsyncBoundary state={visibleState} resourceLabel={t(recoveryState === "synchronizing" ? "synchronizing" : "title")}>
      {(snapshot) => <DashboardBody snapshot={snapshot} />}
    </AsyncBoundary>
  </div>;
}

function DashboardPendingContext({ status }: { readonly status: string }) {
  usePublishViewContext(() => ({
    routeId: "dashboard-v2", routeLabel: t("title"), purpose: t("subtitle"),
    headline: t(status === "loading" ? "loading" : status === "synchronizing" ? "synchronizing" : "unavailable"),
    capturedAt: new Date().toISOString(), glossary: composeGlossary([TERMS.resource]),
    facts: [{ key: "inventory_state", value: status }, { key: "execution_authority", value: false }],
    records: {},
  }), [status]);
  return null;
}

function stateText(key: DashboardState): string { return t(`state.${key}`); }

function stateBadgeText(resource: DashboardResource, lens: DashboardLens): string | null {
  if (lens === "observation") return null;
  const fact = dashboardStateFact(resource, lens);
  if (fact === null) return null;
  if (lens !== "resource") return recordedStateValueText(fact);
  const axis = dashboardStateAxis(resource, lens);
  const axisText = axis === "operational" ? t("operation") : axis === null ? t("resource") : t(axis);
  return `${axisText}: ${recordedStateValueText(fact)}`;
}

function StateBadge({ value, text }: { readonly value: DashboardState; readonly text?: string | null | undefined }) {
  const style = STATE_STYLE[value];
  return <span class="dv2-state" data-tone={style.tone}>{style.symbol} {text ?? stateText(value)}</span>;
}

export function dashboardOriginalHref(search: URLSearchParams = currentRoute().search): string {
  return routeHref("dashboard", {
    params: { data: search.get("data") === "sample" ? "sample" : null },
  });
}

export function dashboardResourceHref(
  resource?: DashboardResource,
  search: URLSearchParams = currentRoute().search,
): string {
  return routeHref("ontology", {
    params: {
      view: "instances",
      instance: resource?.id,
      data: search.get("data") === "sample" ? "sample" : null,
    },
  });
}

function resourceHref(resource?: DashboardResource): string {
  return dashboardResourceHref(resource);
}

export function dashboardSummaryHref(
  status: string,
  targetLens: DashboardLens,
  search: URLSearchParams = currentRoute().search,
): string {
  return routeHref("dashboard-v2", {
    params: {
      data: search.get("data") === "sample" ? "sample" : null,
      state: status || null,
      lens: targetLens === "operation" ? null : targetLens,
    },
  });
}

function DashboardBody({ snapshot }: { readonly snapshot: DashboardSnapshot }) {
  const hasServing = useMemo(
    () => snapshot.resources.some((resource) => resource.states?.serving !== undefined),
    [snapshot],
  );
  const [filters, setFilters] = useState<DashboardFilters>(() => ({ ...EMPTY_DASHBOARD_FILTERS, status: dashboardStatusFilter(currentRoute().search.get("state")) }));
  const [lens, setLens] = useState<DashboardLens>(() => dashboardLens(currentRoute().search.get("lens"), hasServing, currentRoute().search.get("state")));
  const [view, setView] = useState<DashboardView>("honeycomb");
  const [density, setDensity] = useState<"dense" | "comfortable">(snapshot.resources.length > 48 ? "dense" : "comfortable");
  const [width, setWidth] = useState(0);
  const [touch, setTouch] = useState(false);
  const [page, setPage] = useState(0);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const panelRef = useRef<HTMLElement | null>(null);
  useEffect(() => {
    const sync = () => {
      const search = currentRoute().search;
      const rawState = search.get("state");
      setFilters((current) => ({
        ...current,
        status: dashboardStatusFilter(rawState),
      }));
      setLens(dashboardLens(search.get("lens"), hasServing, rawState));
      setPage(0);
    };
    window.addEventListener("popstate", sync);
    window.addEventListener("fdai:route-changed", sync);
    window.addEventListener(ROUTE_STATE_EVENT, sync);
    return () => {
      window.removeEventListener("popstate", sync);
      window.removeEventListener("fdai:route-changed", sync);
      window.removeEventListener(ROUTE_STATE_EVENT, sync);
    };
  }, [hasServing]);
  useEffect(() => {
    if (!hasServing && lens === "serving") {
      setLens("resource");
      setFilters((current) => ({ ...current, status: "" }));
      setPage(0);
    }
  }, [hasServing, lens]);
  useEffect(() => {
    const panel = panelRef.current;
    if (panel === null) return;
    const media = matchMedia("(max-width: 700px), (pointer: coarse)");
    const measure = () => {
      const style = getComputedStyle(panel);
      setWidth(panel.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight));
      setTouch(media.matches);
    };
    const observer = new ResizeObserver(measure);
    observer.observe(panel);
    media.addEventListener("change", measure);
    measure();
    return () => { observer.disconnect(); media.removeEventListener("change", measure); };
  }, []);
  const effectiveDensity = touch ? "comfortable" : density;
  const columns = dashboardMapColumns(width, effectiveDensity);
  const scoped = useMemo(() => dashboardScope(snapshot.resources, filters), [snapshot, filters]);
  const matches = useMemo(() => scoped.filter((resource) => {
    return dashboardStateMatchesFilter(resource, snapshot, lens, filters.status);
  }), [scoped, filters.status, snapshot, lens]);
  const counts = useMemo(() => dashboardCounts(scoped, snapshot, lens), [scoped, snapshot, lens]);
  const legendEntries = useMemo(() => dashboardLegendEntries(counts), [counts]);
  const groups = useMemo(() => {
    const result = new Map<string, { label: string; items: DashboardResource[] }>();
    for (const resource of matches) {
      const key = resource.group ?? "";
      const entry = result.get(key) ?? { label: resource.groupLabel ?? t("missing"), items: [] };
      entry.items.push(resource);
      result.set(key, entry);
    }
    return [...result.entries()];
  }, [matches]);
  const total = view === "groups" ? groups.length : matches.length;
  const limit = view === "groups" ? 6 : view === "honeycomb" && effectiveDensity === "dense" ? columns * 14 : 48;
  const pages = Math.max(1, Math.ceil(total / limit));
  const currentPage = Math.min(page, pages - 1);
  const displayed = useMemo(() => view === "groups" ? [] : matches.slice(currentPage * limit, (currentPage + 1) * limit), [view, matches, currentPage, limit]);
  const selected = snapshot.resources.find((resource) => resource.id === selectedId) ?? null;
  const unknownReason = selected ? dashboardUnknownReason(selected, snapshot) : null;
  const hasActiveFilters = Boolean(filters.subscription || filters.group !== "" || filters.type || filters.query || filters.status);
  const syncRouteState = (nextStatus: DashboardFilters["status"], nextLens: DashboardLens) => {
    const search = currentRoute().search;
    const omitOperationLens = nextLens === "operation"
      && (nextStatus === "known" || nextStatus === "not-provided" || nextStatus === "not-applicable");
    const href = routeHref("dashboard-v2", {
      params: {
        data: search.get("data") === "sample" ? "sample" : null,
        state: nextStatus || null,
        lens: (nextLens === "resource" && !nextStatus) || omitOperationLens ? null : nextLens,
      },
    });
    if (`${window.location.pathname}${window.location.search}` !== href) {
      replaceRouteState(href);
    }
  };
  const update = <K extends keyof DashboardFilters>(key: K, value: DashboardFilters[K]) => {
    if (key === "status") {
      syncRouteState(value as DashboardFilters["status"], lens);
    }
    setFilters((current) => ({ ...current, [key]: value, ...(key === "subscription" ? { group: "" } : {}) }));
    setPage(0);
  };
  const toggleStatus = (key: DashboardFilters["status"]) => {
    const nextStatus = filters.status === key ? "" : key;
    update("status", nextStatus);
  };
  const pinAndRevealResource = (resourceId: string, targetLens?: DashboardLens) => {
    setSelectedId(resourceId);
    const indexInMatches = matches.findIndex((item) => item.id === resourceId);
    if (indexInMatches >= 0) {
      if (view !== "groups") setPage(Math.floor(indexInMatches / limit));
      return;
    }
    const activeLens = targetLens ?? lens;
    if (activeLens !== lens) setLens(activeLens);
    setFilters(EMPTY_DASHBOARD_FILTERS);
    syncRouteState("", activeLens);
    const fullIndex = snapshot.resources.findIndex((item) => item.id === resourceId);
    if (fullIndex >= 0 && view !== "groups") {
      setPage(Math.floor(fullIndex / limit));
    } else {
      setPage(0);
    }
  };
  const types = useMemo(() => {
    const available = dashboardScope(snapshot.resources, filters, false);
    const result = new Map<string, SearchableSelectOption>();
    for (const resource of available) {
      const previous = result.get(resource.type);
      result.set(resource.type, { value: resource.type, label: dashboardTypeLabel(resource), description: resource.type, keywords: dashboardTypeKeywords(resource.type), count: (previous?.count ?? 0) + 1 });
    }
    if (filters.type && !result.has(filters.type)) {
      const original = snapshot.resources.find((resource) => resource.type === filters.type);
      result.set(filters.type, { value: filters.type, label: original ? dashboardTypeLabel(original) : filters.type, description: filters.type, keywords: dashboardTypeKeywords(filters.type), count: 0 });
    }
    return [{ value: "", label: t("allTypes"), count: available.length }, ...result.values()];
  }, [snapshot, filters]);
  const operations = useMemo(
    () => dashboardCounts(snapshot.resources, snapshot, "operation"),
    [snapshot],
  );
  const resourceStates = useMemo(
    () => dashboardCounts(snapshot.resources, snapshot, "resource"),
    [snapshot],
  );
  const unknownCounts = useMemo(
    () => dashboardUnknownCounts(snapshot.resources, snapshot),
    [snapshot],
  );
  const known = snapshot.resources.length
    - (operations.get("unknown") ?? 0)
    - (operations.get("stale") ?? 0)
    - (operations.get("not-applicable") ?? 0)
    - (operations.get("not-provided") ?? 0);
  const servingRecorded = useMemo(
    () => dashboardServingRecordedCount(snapshot.resources),
    [snapshot],
  );
  const provisioningRecorded = useMemo(
    () => snapshot.resources.filter(
      (resource) => resource.states?.provisioning.value != null,
    ).length,
    [snapshot],
  );
  const highlights = useMemo(
    () => dashboardAttentionHighlights(snapshot.resources, snapshot, 3),
    [snapshot],
  );
  const options = (axis: "subscription" | "group") => [...new Map(snapshot.resources
    .filter((resource) => axis !== "group" || !filters.subscription || resource.subscription === filters.subscription)
    .filter((resource) => resource[axis] !== null)
    .map((resource) => [resource[axis]!, (axis === "group" ? resource.groupLabel : resource.subscriptionLabel) ?? resource[axis]!])).entries()];
  usePublishViewContext(() => ({
    routeId: "dashboard-v2", routeLabel: t("title"), purpose: t("subtitle"), headline: t("boundary"),
    capturedAt: new Date().toISOString(),
    glossary: composeGlossary([TERMS.resource]),
    facts: [
      { key: "received_resources", value: snapshot.resources.length, observedAt: snapshot.at },
      { key: "matched_resources", value: matches.length },
      { key: "inventory_truncated", value: snapshot.truncated },
      { key: "snapshot_freshness", value: snapshot.freshness },
      { key: "query_total", value: snapshot.totalCount ?? null },
      { key: "recorded_availability_count", value: snapshot.resources.filter((resource) => resource.states?.availability.value != null).length },
      { key: "execution_authority", value: false },
    ],
    records: { selected_resource: selected ? [{ id: selected.id, name: selected.name, type: selected.type, reported_status: selected.status, recorded_states: selected.states ?? null, snapshot_id: snapshot.id }] : [] },
  }), [snapshot, matches.length, selected]);
  return <>
    <section class="dv2-snapshot-card" aria-label={t("scope")}>
      <div class="dv2-scope">
        <div class="dv2-scope-heading"><strong>{t("scope")}</strong><span>{snapshot.recordedStates ? t("inventoryScope") : snapshot.scope ?? t("missing")}</span></div>
        <div class="dv2-snapshot-meta"><strong>{t("snapshotAt")}</strong><p>{date(snapshot.at)}</p>{!snapshot.recordedStates && <StateBadge value={snapshot.freshness} />}</div>
        <p class="dv2-scope-boundary">{t("boundary")}</p>
      </div>
      {(snapshot.truncated || snapshot.limitations.length > 0) && <p class="dv2-notice" role="status">{t("partial")}</p>}
      {!snapshot.recordedStates && (snapshot.observationKind !== "OBSERVED" || !snapshot.id || !snapshot.source) && <p class="dv2-notice">{t("unverified")}</p>}
      {snapshot.freshness === "stale" && <p class="dv2-notice">{t("stale")}</p>}
      <div class="dv2-summary">
        {([
          ["received", snapshot.resources.length, "", "resource"],
          ["known", known, "known", "operation"],
          ["needsReview", resourceStates.get("unknown") ?? 0, "unknown", "resource"],
          ["notProvided", operations.get("not-provided") ?? 0, "not-provided", "operation"],
          ["notApplicable", operations.get("not-applicable") ?? 0, "not-applicable", "operation"],
          ["provisioningRecorded", provisioningRecorded, "known", "provisioning"],
        ] as const).map(([label, value, status, targetLens]) => {
          const href = dashboardSummaryHref(status, targetLens);
          const isActive = filters.status === status && lens === targetLens;
          return <a href={href} key={label} data-active={isActive ? "true" : undefined} aria-current={isActive ? "true" : undefined} onClick={(event) => {
            if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
            event.preventDefault();
            if (status !== "" && isActive) {
              syncRouteState("", "resource");
              setFilters(EMPTY_DASHBOARD_FILTERS); setLens("resource"); setView("honeycomb"); setPage(0);
              return;
            }
            replaceRouteState(href);
            setFilters({ ...EMPTY_DASHBOARD_FILTERS, status }); setLens(targetLens); setView(status === "" ? "honeycomb" : "list"); setPage(0);
          }}><strong>{number(value)}</strong><span>{t(label)}</span></a>;
        })}
        {hasServing && (() => {
          const servingHref = dashboardSummaryHref("serving", "serving");
          const isServingActive = filters.status === "serving" && lens === "serving";
          return <a href={servingHref} data-active={isServingActive ? "true" : undefined} aria-current={isServingActive ? "true" : undefined} onClick={(event) => {
            if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
            event.preventDefault();
            if (isServingActive) {
              syncRouteState("", "resource");
              setFilters(EMPTY_DASHBOARD_FILTERS); setLens("resource"); setView("honeycomb"); setPage(0);
              return;
            }
            replaceRouteState(servingHref);
            setFilters({ ...EMPTY_DASHBOARD_FILTERS, status: "serving" }); setLens("serving"); setView("list"); setPage(0);
          }}><strong>{number(servingRecorded)}</strong><span>{t("servingRecorded")}</span></a>;
        })()}
      </div>
    </section>
    <div class="dv2-workspace">
      <section class="dv2-resource-panel" ref={panelRef} aria-labelledby="dashboard-v2-landscape-title">
        <header class="dv2-panel-head"><div><h3 id="dashboard-v2-landscape-title">{t("landscape")}</h3><p>{t("mapHelp")}</p></div>
          <div class="dv2-controls" role="group" aria-label={t("landscape")}>{(["honeycomb", "list", "groups"] as const).map((key) =>
            <button type="button" class="cs-control-button" key={key} aria-pressed={view === key} onClick={() => { setView(key); setPage(0); }}>{t(key)}</button>)}</div></header>
        <div class="dv2-lenses"><div class="dv2-controls" role="group" aria-label={t("observation")}>
          {([
            "resource",
            "operation",
            "provisioning",
            ...(hasServing ? ["serving"] as const : []),
            "availability",
            "observation",
          ] as const).map((key) => <button type="button" class="cs-control-button" key={key} aria-pressed={lens === key} onClick={() => { setLens(key); setFilters((current) => ({ ...current, status: "" })); setPage(0); syncRouteState("", key); }}>{t(key)}</button>)}
        </div>{view === "honeycomb" && <div class="dv2-controls" role="group" aria-label={t("dense")}>{(["dense", "comfortable"] as const).map((key) =>
          <button type="button" class="cs-control-button" key={key} aria-pressed={effectiveDensity === key} disabled={key === "dense" && touch} onClick={() => { setDensity(key); setPage(0); }}>{t(key)}</button>)}</div>}</div>
        <div class="dv2-filters">
          <SelectField
            size="sm"
            label={t("subscription")}
            value={filters.subscription}
            options={[
              { value: "", label: t("allSubscriptions") },
              ...options("subscription").map(([value, label]) => ({ value, label })),
            ]}
            onChange={(value) => update("subscription", value)}
          />
          <SelectField
            size="sm"
            label={t("group")}
            value={filters.group === null ? "missing" : `group:${filters.group}`}
            options={[
              { value: "group:", label: t("allGroups") },
              { value: "missing", label: t("missing") },
              ...options("group").map(([value, label]) => ({ value: `group:${value}`, label })),
            ]}
            onChange={(value) => update("group", value === "missing" ? null : value.slice(6))}
          />
          <SearchableSelect label={t("type")} value={filters.type} options={types} onChange={(value) => update("type", value)} placeholder={t("typePlaceholder")} emptyLabel={t("typeEmpty")} helpText={t("typeHelp")} resultsLabel={(shown, total) => t("typeResults", { shown, total })} />
          <SearchInput
            size="sm"
            label={t("find")}
            value={filters.query}
            maxLength={256}
            placeholder={t("searchPlaceholder")}
            clearLabel={t("clear")}
            onInput={(value) => update("query", value)}
            onClear={() => update("query", "")}
          />
        </div>
        <div class="dv2-meta"><span role="status">{view === "groups" ? t("groupShown", { shown: Math.min(6, Math.max(0, groups.length - currentPage * 6)), matches: number(matches.length) }) : t("shown", { shown: number(displayed.length), matches: number(matches.length), received: number(snapshot.resources.length) })}</span><button type="button" class={`cs-control-button is-quiet${hasActiveFilters ? " is-active" : ""}`} onClick={() => { setFilters(EMPTY_DASHBOARD_FILTERS); setPage(0); syncRouteState("", lens); }}>{t("clear")}</button></div>
        <div class="dv2-legend" role="group" aria-label={t("allStates")} data-filtered={filters.status ? "true" : undefined}><button type="button" class="cs-control-button" aria-pressed={!filters.status} onClick={() => update("status", "")}>{t("allStates")} {number(scoped.length)}</button>
          {filters.status === "known" && <button type="button" class="cs-control-button" aria-pressed={true} onClick={() => toggleStatus("known")}><StateBadge value="fresh" text={`${t(lens === "provisioning" ? "provisioningRecorded" : "known")} ${number(matches.length)}`} /></button>}
          {legendEntries.map(([key, count]) => <button type="button" class="cs-control-button" key={key} aria-pressed={filters.status === key} onClick={() => toggleStatus(key)}><StateBadge value={key} text={`${stateText(key)} ${number(count)}`} /></button>)}</div>
        {matches.length === 0 ? <EmptyState title={t("empty")} body={t("emptyBody")} /> : view === "honeycomb"
          ? <DashboardResourceMap resources={displayed} snapshot={snapshot} lens={lens} density={effectiveDensity} columns={columns} selectedId={selectedId} onSelect={setSelectedId} labels={{ resource: t("resource"), operation: t("operation"), provisioning: t("provisioning"), serving: t("serving"), availability: t("availability"), observation: t("observation"), observedAt: t("observedAt"), snapshotAt: t("snapshotAt"), missing: t("missing"), state: stateText }} />
          : view === "list" ? <div class="dv2-table-wrap"><table><thead><tr><th>{t("find")}</th><th>{t("type")}</th><th>{t(lens)}</th><th>{t("group")}</th></tr></thead><tbody>{displayed.map((resource) => {
            const fallback = dashboardFallbackPresentation(resource, snapshot, lens);
            return <tr key={resource.id}><td><button type="button" class="dv2-link" aria-pressed={selectedId === resource.id} onClick={() => setSelectedId(resource.id)}>{resource.name}</button></td><td>{resource.type}</td><td><div class="dv2-cell-states"><StateBadge value={dashboardResourceState(resource, snapshot, lens)} text={stateBadgeText(resource, lens)} />{fallback && <StateBadge value={fallback.state} text={stateBadgeText(resource, "resource")} />}</div></td><td>{resource.groupLabel ?? t("missing")}</td></tr>;
          })}</tbody></table></div>
          : <div class="dv2-groups">{groups.slice(currentPage * 6, (currentPage + 1) * 6).map(([key, group]) =>
            <section key={key}><button type="button" class="dv2-link" onClick={() => { update("group", key || null); setView("honeycomb"); }}>{group.label} / {number(group.items.length)}</button><div>{dashboardLegendEntries(dashboardCounts(group.items, snapshot, lens)).map(([stateKey, count]) => <StateBadge key={stateKey} value={stateKey} text={`${stateText(stateKey)} ${number(count)}`} />)}</div></section>)}</div>}
        {pages > 1 && <nav class="dv2-pagination" aria-label={t("page", { page: currentPage + 1, pages })}><button type="button" class="cs-control-button" disabled={currentPage === 0} onClick={() => setPage(currentPage - 1)}>{t("previous")}</button><span>{t("page", { page: currentPage + 1, pages })}</span><button type="button" class="cs-control-button" disabled={currentPage + 1 >= pages} onClick={() => setPage(currentPage + 1)}>{t("next")}</button></nav>}
        <p class="dv2-note">{t(lens === "resource" ? "resourceHelp" : lens === "operation" ? "operationHelp" : lens === "provisioning" ? "provisioningHelp" : lens === "serving" ? "servingHelp" : lens === "availability" ? "availabilityHelp" : "observationHelp")}</p>
        <p class="dv2-note">{t("pageBoundary")}</p>
      </section>
      <aside class={`dv2-side${selected ? " has-selection" : ""}`}>
        {selected ? <section class="dv2-inspector" aria-label={t("selected")}>
          <header><h3>{selected.name}</h3><button type="button" class="cs-control-button" onClick={() => setSelectedId(null)}>{t("clearSelection")}</button></header>
          <p>{selected.type}</p><p class="dv2-note">{selected.subscriptionLabel ?? t("missing")} / {selected.groupLabel ?? t("missing")}</p>
          {(view === "groups" || !displayed.some((resource) => resource.id === selected.id)) && <p class="dv2-notice">{t("outside")}</p>}
          {selected.states && <RecordedStateFacts states={selected.states} />}
          {!selected.states && <dl>{(["operation", "availability", "observation"] as const).map((key) => <div><dt>{t(key)}</dt><dd><StateBadge value={dashboardResourceState(selected, snapshot, key)} /></dd></div>)}
            <div><dt>{t("reported")}</dt><dd>{selected.status || t("missing")}</dd></div><div><dt>{t("observedAt")}</dt><dd>{date(selected.observedAt)}</dd></div></dl>}
          {unknownReason && <p class="dv2-note">{t(unknownReason)}</p>}
          <a href={resourceHref(selected)}>{t("inspectOntology")}</a>
          <details><summary>{t("evidence")}</summary><pre>{JSON.stringify({ snapshot_id: snapshot.id, snapshot_at: snapshot.at, source: snapshot.source, ontology_generation: snapshot.ontologyGeneration, ontology_manifest_digest: snapshot.ontologyManifestDigest, observation_kind: snapshot.observationKind, resource: selected, execution_authority: false }, null, 2)}</pre></details>
        </section> : <section class="dv2-attention" aria-labelledby="dashboard-v2-attention-title"><header class="dv2-attention-head"><h3 id="dashboard-v2-attention-title">{t("checkFirst")}</h3><p class="dv2-note">{t("checkHelp")}</p></header>
          {highlights.length === 0 ? <p>{t("noHighlights")}</p> : highlights.map(({ resource, lens: highlightLens, state: highlightState, guideKey, stateCount }) => <div class="dv2-attention-card" key={resource.id}>
            <StateBadge value={dashboardResourceState(resource, snapshot, highlightLens)} text={stateBadgeText(resource, highlightLens)} />
            <a class="dv2-link" href={resourceHref(resource)}>{resource.name}</a>
            <p class="dv2-note">{dashboardTypeLabel(resource)}{resource.groupLabel ? ` · ${resource.groupLabel}` : ""} ({resource.type})</p>
            <p class="dv2-attention-guide">{t(guideKey)}</p>
            <div class="dv2-attention-actions">
              <button type="button" class="cs-control-button is-quiet" onClick={() => pinAndRevealResource(resource.id, highlightLens)}>{t("pinResource")}</button>
              <button type="button" class="cs-control-button is-quiet" onClick={() => { setLens(highlightLens); setFilters((current) => ({ ...current, status: highlightState })); setPage(0); syncRouteState(highlightState, highlightLens); }}>{t("filterStateCount", { count: number(stateCount) })}</button>
            </div>
          </div>)}
          <a href={resourceHref()}>{t("browseOntology")}</a></section>}
      </aside>
      <section class="dv2-coverage" aria-labelledby="dashboard-v2-coverage-title"><header class="dv2-coverage-head"><h3 id="dashboard-v2-coverage-title">{t("coverage")}</h3></header><dl>
        <div><dt>{t("inventoryCoverage")}</dt><dd>{t(snapshot.truncated || snapshot.limitations.length ? "partialProjection" : "completeProjection")}<p>{snapshot.recordedStates ? t("queryTotal", { total: number(snapshot.totalCount ?? snapshot.resources.length) }) : t("excluded", { count: snapshot.excludedContainers })}</p><p>{snapshot.recordedStates ? t("operationalOnly") : t("excludedAuthorization", { count: snapshot.excludedAuthorization })}</p></dd></div>
        <div><dt>{t("source")}</dt><dd>{snapshot.source ?? t("missing")}<p>{t("snapshot")}: {snapshot.id ?? t("missing")}</p><p>{t("ontologyGeneration")}: {snapshot.ontologyGeneration ?? t("missing")}</p></dd></div>
        <div><dt>{t("unknownCauses")}</dt><dd>{unknownCounts.size === 0 ? t("noneRecorded") : <ul>{[...unknownCounts].map(([reason, count]) => <li key={reason}>{t(reason)}: {number(count)}</li>)}</ul>}</dd></div>
        <div><dt>{t("availabilityCoverage")}</dt><dd>{t("availabilityHelp")}</dd></div>
        <div><dt>{t("historyCoverage")}</dt><dd>{t("historyUnavailable")} <a href={resourceHref(selected ?? undefined)}>{t("inspectOntology")}</a></dd></div>
      </dl>{snapshot.pendingChanges !== null && <p>{t("pending", { count: snapshot.pendingChanges })}</p>}
        {snapshot.limitations.length > 0 && <details><summary>{t("evidence")}</summary><ul>{snapshot.limitations.map((reason) => <li key={reason}>{reason}</li>)}</ul></details>}
        <p class="dv2-note">{t("readOnly")}</p>
      </section>
    </div>
    <span class="sr-only" role="status">{selected ? t("pinned", { name: selected.name }) : ""}</span>
  </>;
}
