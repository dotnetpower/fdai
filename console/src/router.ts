// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { resolvePanels } from "./panels";

const ROUTE_EVENT = "fdai:route-changed";
export const ROUTE_STATE_EVENT = "fdai:route-state-changed";
let transientRoute: ConsoleRoute | null = null;

export const PANEL_PATHS: Readonly<Record<string, string>> = {
  dashboard: "/overview",
  "dashboard-v2": "/resource-dashboard",
  live: "/live",
  gpu: "/gpu-monitoring",
  incidents: "/incidents",
  agents: "/agents",
  "hil-queue": "/approvals",
  provision: "/provisioning",
  onboarding: "/onboarding",
  "detection-readiness": "/detection-coverage",
  "alert-quality": "/alert-quality",
  "configuration-baselines": "/configuration-baselines",
  processes: "/processes",
  "workflow-apps": "/workflow-apps",
  "scheduler-runs": "/scheduler-runs",
  "background-tasks": "/background-tasks",
  "automation-blueprints": "/automation-blueprints",
  "scheduled-continuations": "/scheduled-continuations",
  "conversation-delivery": "/conversation-delivery",
  "conversation-assurance": "/conversation-assurance",
  "conversation-search": "/conversation-search",
  reports: "/reports",
  "agent-activity": "/agent-activity",
  audit: "/audit",
  "browser-evidence": "/browser-evidence",
  "forecast-learning": "/forecast-learning",
  "assurance-twin": "/assurance-twin",
  "code-security": "/code-security",
  trace: "/trace",
  rca: "/root-cause-analysis",
  architecture: "/architecture",
  ontology: "/ontology",
  pantheon: "/pantheon",
  handover: "/agent-oversight",
  rules: "/rules",
  "workflow-builder": "/workflow-builder",
  skills: "/skills",
  knowledge: "/knowledge",
  documents: "/documents",
  github: "/github",
  gitlab: "/gitlab",
  "azure-devops": "/azure-devops",
  "blast-radius": "/blast-radius",
  "promotion-gates": "/promotion-gates",
  "context-selection-comparisons": "/context-selection-comparisons",
  scope: "/scope",
  "llm-cost": "/llm-cost",
  "cost-governance": "/cost-governance",
  "aks-commerce": "/aks-commerce",
  "settings-general": "/settings/general",
  "settings-environment": "/settings/environment-and-deployment",
  "settings-models": "/settings/models",
  "settings-runtime": "/settings/runtime-policies",
  "settings-memory": "/settings/memory",
  "settings-iam": "/settings/iam",
  "settings-integrations": "/settings/integrations",
  "settings-diagnostics": "/settings/diagnostics",
  "operating-outcomes": "/operating-outcomes",
  "control-assurance": "/control-assurance",
  verticals: "/verticals",
  "trust-routing": "/trust-routing",
  labs: "/labs",
  capabilities: "/capabilities",
};

const PATH_ALIASES: Readonly<Record<string, string>> = {
  "/dashboard-v2": "dashboard-v2",
  "/detection-readiness": "detection-readiness",
  "/handover": "handover",
  "/settings": "settings-general",
  "/processes/scheduler-runs": "scheduler-runs",
};

const LEGACY_ALIASES: Readonly<Record<string, string>> = {
  dashboard: "dashboard",
  "hil-queue": "hil-queue",
};

export interface ConsoleRoute {
  readonly panelId: string;
  readonly pathname: string;
  readonly canonicalPathname: string;
  readonly matched: boolean;
  readonly segments: readonly string[];
  readonly search: URLSearchParams;
}

function normalizePathname(pathname: string): string {
  const withLeadingSlash = pathname.startsWith("/") ? pathname : `/${pathname}`;
  const normalized = withLeadingSlash.replace(/\/+/g, "/").replace(/\/$/, "");
  return normalized === "" ? "/" : normalized;
}

export function isPanelRegistered(panelId: string): boolean {
  return resolvePanels().some((panel) => panel.id === panelId);
}

export function panelPath(panelId: string): string {
  if (!isPanelRegistered(panelId)) return PANEL_PATHS.dashboard!;
  const explicit = PANEL_PATHS[panelId];
  return explicit ?? `/${panelId}`;
}

export function routeHref(
  panelId: string,
  options: {
    readonly segments?: readonly string[];
    readonly params?: Readonly<Record<string, string | number | null | undefined>>;
  } = {},
): string {
  if (!isPanelRegistered(panelId)) {
    const search = new URLSearchParams();
    const dataParam = options.params?.data;
    if (dataParam !== null && dataParam !== undefined && dataParam !== "") {
      search.set("data", String(dataParam));
    }
    const query = search.toString();
    return query ? `${PANEL_PATHS.dashboard!}?${query}` : PANEL_PATHS.dashboard!;
  }
  const suffix = (options.segments ?? [])
    .map((segment) => encodeURIComponent(segment.trim().toLowerCase().replace(/[\s_]+/g, "-")))
    .join("/");
  const path = `${panelPath(panelId)}${suffix ? `/${suffix}` : ""}`;
  const search = new URLSearchParams();
  for (const [key, value] of Object.entries(options.params ?? {})) {
    if (value !== null && value !== undefined && value !== "") search.set(key, String(value));
  }
  const query = search.toString();
  return query ? `${path}?${query}` : path;
}

export function parseConsoleRoute(pathname: string, search = ""): ConsoleRoute {
  const normalized = normalizePathname(pathname);
  const rawAliasPanel = PATH_ALIASES[normalized];
  const aliasPanel =
    rawAliasPanel !== undefined && isPanelRegistered(rawAliasPanel)
      ? rawAliasPanel
      : undefined;
  const matchedRoute = registeredPanelRoutes().find(
    (candidate) => normalized === candidate.path || normalized.startsWith(`${candidate.path}/`),
  );
  const matchedPanel = aliasPanel ?? matchedRoute?.panelId;
  const panelId = matchedPanel ?? "dashboard";
  const matchedPath = aliasPanel === undefined ? matchedRoute?.path : normalized;
  const rawSegments = matchedPanel === undefined || matchedPath === undefined
    ? []
    : normalized
      .slice(matchedPath.length)
      .split("/")
      .filter(Boolean);
  let detailSegments: readonly string[] = [];
  try {
    detailSegments = rawSegments.map(decodeURIComponent);
  } catch {
    return {
      panelId: "dashboard",
      pathname: normalized,
      canonicalPathname: panelPath("dashboard"),
      matched: false,
      segments: [],
      search: new URLSearchParams(search.startsWith("?") ? search.slice(1) : search),
    };
  }
  const preservesExactSegments = panelId === "processes"
    || panelId === "ontology"
    || panelId === "cost-governance";
  const canonicalPathname = preservesExactSegments && detailSegments.length > 0
    ? `${panelPath(panelId)}/${detailSegments.map(encodeURIComponent).join("/")}`
    : routeHref(panelId, { segments: detailSegments });
  return {
    panelId,
    pathname: normalized,
    canonicalPathname,
    matched: matchedPanel !== undefined,
    segments: detailSegments,
    search: new URLSearchParams(search.startsWith("?") ? search.slice(1) : search),
  };
}

export function registeredPanelRoutes(): readonly { readonly panelId: string; readonly path: string }[] {
  const routes = resolvePanels().map((panel) => ({ panelId: panel.id, path: panelPath(panel.id) }));
  const paths = new Map<string, string>();
  for (const route of routes) {
    const existing = paths.get(route.path);
    if (existing !== undefined && existing !== route.panelId) {
      throw new Error(`Duplicate console panel path ${route.path}: ${existing}, ${route.panelId}`);
    }
    if (!/^\/[a-z0-9]+(?:[/-][a-z0-9]+)*$/.test(route.path)) {
      throw new Error(`Console panel path MUST be lowercase kebab-case: ${route.path}`);
    }
    paths.set(route.path, route.panelId);
  }
  for (const [aliasPath, aliasPanel] of Object.entries(PATH_ALIASES)) {
    const canonicalPanel = paths.get(aliasPath);
    if (canonicalPanel !== undefined && canonicalPanel !== aliasPanel) {
      throw new Error(`Console alias path collides with panel path ${aliasPath}`);
    }
  }
  return routes.sort((left, right) => right.path.length - left.path.length);
}

export function legacyHashHref(hash: string): string | null {
  if (!hash.startsWith("#")) return null;
  let decoded = hash;
  try {
    decoded = decodeURIComponent(hash);
  } catch {
    return null;
  }
  const raw = decoded.replace(/^#\/?/, "");
  if (!raw) return PANEL_PATHS.dashboard!;
  const [legacyId = "", query = ""] = raw.split("?", 2);
  const panelId = LEGACY_ALIASES[legacyId] ?? legacyId;
  if (!isPanelRegistered(panelId)) return null;
  const path = panelPath(panelId);
  return query ? `${path}?${query}` : path;
}

export function currentRoute(): ConsoleRoute {
  if (transientRoute !== null) return transientRoute;
  if (typeof window === "undefined") return parseConsoleRoute("/overview");
  return parseConsoleRoute(window.location.pathname, window.location.search);
}

export function hasTransientRoute(): boolean {
  return transientRoute !== null;
}

export function openTransientSettingsRoute(href = panelPath("settings-general")): void {
  if (typeof window === "undefined") return;
  const url = new URL(href, window.location.origin);
  let route = parseConsoleRoute(url.pathname, url.search);
  let panel = resolvePanels().find((candidate) => candidate.id === route.panelId);
  if (panel?.group !== "settings" && url.pathname.startsWith("/settings/")) {
    route = parseConsoleRoute(panelPath("settings-general"), url.search);
    panel = resolvePanels().find((candidate) => candidate.id === route.panelId);
  }
  if (panel?.group !== "settings") {
    throw new Error(`Transient Settings route MUST target a Settings panel: ${url.pathname}`);
  }
  transientRoute = route;
  window.dispatchEvent(new Event(ROUTE_EVENT));
}

export function closeTransientRoute(): void {
  if (typeof window === "undefined" || transientRoute === null) return;
  transientRoute = null;
  window.dispatchEvent(new Event(ROUTE_EVENT));
}

export function shouldReplaceUnmatchedRoute(route: ConsoleRoute, hash: string): boolean {
  return !route.matched && hash === "";
}

export function shouldResetScroll(currentPathname: string, nextPathname: string): boolean {
  return normalizePathname(currentPathname) !== normalizePathname(nextPathname);
}

interface ConsoleScrollRoot {
  querySelector(selector: string): { scrollTo(options: ScrollToOptions): void } | null;
}

export function resetConsoleScroll(root: ConsoleScrollRoot): void {
  root.querySelector(".shell-body > main")?.scrollTo({ top: 0, left: 0, behavior: "auto" });
}

export function navigate(href: string, replace = false, state: unknown = null): void {
  if (typeof window === "undefined") return;
  const url = new URL(href, window.location.origin);
  const nextRoute = parseConsoleRoute(url.pathname, url.search);
  const nextPanel = resolvePanels().find((panel) => panel.id === nextRoute.panelId);
  if (transientRoute !== null && nextPanel?.group === "settings") {
    transientRoute = nextRoute;
    window.dispatchEvent(new Event(ROUTE_EVENT));
    return;
  }
  transientRoute = null;
  let targetHref = `${url.pathname}${url.search}${url.hash}`;
  if (!nextRoute.matched && url.hash === "") {
    const dataParam = url.searchParams.get("data");
    targetHref = dataParam
      ? `${nextRoute.canonicalPathname}?data=${encodeURIComponent(dataParam)}`
      : nextRoute.canonicalPathname;
  }
  const resetScroll = shouldResetScroll(
    window.location.pathname,
    !nextRoute.matched && url.hash === "" ? nextRoute.canonicalPathname : url.pathname,
  );
  const method = replace ? "replaceState" : "pushState";
  window.history[method](state, "", targetHref);
  window.dispatchEvent(new Event(ROUTE_EVENT));
  if (resetScroll) {
    window.scrollTo({ top: 0, left: 0, behavior: "auto" });
    resetConsoleScroll(document);
  }
}

/** Replace the current clean URL without notifying the route boundary.
 * Use this for free-text controls whose component already owns the next
 * state. The lightweight state event refreshes URL-derived controls without
 * remounting the panel or dropping input focus. */
export function replaceRouteState(href: string): void {
  if (typeof window === "undefined") return;
  const url = new URL(href, window.location.origin);
  window.history.replaceState(
    window.history.state,
    "",
    `${url.pathname}${url.search}${url.hash}`,
  );
  window.dispatchEvent(new Event(ROUTE_STATE_EVENT));
}

export function pushRouteState(href: string, state: unknown = null): void {
  if (typeof window === "undefined") return;
  const url = new URL(href, window.location.origin);
  window.history.pushState(state, "", `${url.pathname}${url.search}${url.hash}`);
  window.dispatchEvent(new Event(ROUTE_STATE_EVENT));
}

export function installNavigationListener(onRoute: () => void): () => void {
  if (typeof window === "undefined") return () => undefined;
  const onHistoryRoute = () => {
    transientRoute = null;
    onRoute();
  };
  const onClick = (event: MouseEvent) => {
    if (
      event.defaultPrevented ||
      event.button !== 0 ||
      event.metaKey ||
      event.ctrlKey ||
      event.shiftKey ||
      event.altKey
    ) return;
    const target = event.target as Element | null;
    const anchor = target?.closest("a[href]") as HTMLAnchorElement | null;
    if (!anchor || anchor.target || anchor.hasAttribute("download")) return;
    const url = new URL(anchor.href, window.location.origin);
    const sameDocumentFragment =
      url.hash !== "" &&
      normalizePathname(url.pathname) === normalizePathname(window.location.pathname) &&
      url.search === window.location.search;
    if (url.origin !== window.location.origin || sameDocumentFragment) return;
    event.preventDefault();
    navigate(`${url.pathname}${url.search}${url.hash}`);
  };
  window.addEventListener("popstate", onHistoryRoute);
  window.addEventListener(ROUTE_EVENT, onRoute);
  document.addEventListener("click", onClick);
  return () => {
    window.removeEventListener("popstate", onHistoryRoute);
    window.removeEventListener(ROUTE_EVENT, onRoute);
    document.removeEventListener("click", onClick);
  };
}

export function migrateLegacyHash(): void {
  if (typeof window === "undefined" || !window.location.hash) return;
  const target = legacyHashHref(window.location.hash);
  if (target !== null) navigate(target, true);
}
