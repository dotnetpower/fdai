// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, test, vi } from "vitest";
import {
  closeTransientRoute,
  currentRoute,
  hasTransientRoute,
  legacyHashHref,
  navigate,
  openTransientSettingsRoute,
  panelPath,
  parseConsoleRoute,
  pushRouteState,
  replaceRouteState,
  resetConsoleScroll,
  ROUTE_STATE_EVENT,
  registeredPanelRoutes,
  routeHref,
  shouldResetScroll,
  shouldReplaceUnmatchedRoute,
} from "./router";

describe("clean console routes", () => {
  test("keeps all four Cost Governance tabs on production paths", () => {
    expect(panelPath("cost-governance")).toBe("/cost-governance");
    expect(routeHref("cost-governance", { segments: ["overview"] }))
      .toBe("/cost-governance/overview");
    expect(parseConsoleRoute("/cost-governance/resource-efficiency").segments)
      .toEqual(["resource-efficiency"]);
    expect(parseConsoleRoute("/cost-governance/optimization-cases").panelId)
      .toBe("cost-governance");
    expect(parseConsoleRoute("/cost-governance/outcomes").canonicalPathname)
      .toBe("/cost-governance/outcomes");
  });
  test("maps internal panel ids to user-facing kebab-case paths", () => {
    expect(panelPath("dashboard")).toBe("/overview");
    expect(panelPath("dashboard-v2")).toBe("/resource-dashboard");
    expect(parseConsoleRoute("/resource-dashboard").panelId).toBe("dashboard-v2");
    expect(parseConsoleRoute("/dashboard-v2", "?locale=ko")).toMatchObject({
      panelId: "dashboard-v2",
      canonicalPathname: "/resource-dashboard",
    });
    expect(parseConsoleRoute("/overview").panelId).toBe("dashboard");
    expect(panelPath("hil-queue")).toBe("/approvals");
    expect(panelPath("agent-activity")).toBe("/agent-activity");
    expect(panelPath("handover")).toBe("/agent-oversight");
    expect(panelPath("detection-readiness")).toBe("/detection-coverage");
    expect(parseConsoleRoute("/detection-readiness")).toMatchObject({
      panelId: "detection-readiness",
      canonicalPathname: "/detection-coverage",
    });
    expect(panelPath("scheduler-runs")).toBe("/scheduler-runs");
    expect(panelPath("scheduled-continuations")).toBe("/scheduled-continuations");
    expect(panelPath("conversation-delivery")).toBe("/conversation-delivery");
    expect(panelPath("browser-evidence")).toBe("/browser-evidence");
    expect(panelPath("forecast-learning")).toBe("/forecast-learning");
    expect(panelPath("architecture")).toBe("/architecture");
    expect(parseConsoleRoute("/architecture").panelId).toBe("architecture");
    expect(panelPath("knowledge")).toBe("/knowledge");
    expect(panelPath("github")).toBe("/github");
    expect(panelPath("gitlab")).toBe("/gitlab");
    expect(panelPath("azure-devops")).toBe("/azure-devops");
    expect(panelPath("documents")).toBe("/documents");
    expect(panelPath("labs")).toBe("/labs");
    expect(panelPath("settings-general")).toBe("/settings/general");
    expect(panelPath("settings-environment")).toBe("/settings/environment-and-deployment");
    expect(routeHref("settings-environment", { segments: ["deployment"] }))
      .toBe("/settings/environment-and-deployment/deployment");
    expect(panelPath("settings-models")).toBe("/settings/models");
    expect(panelPath("settings-runtime")).toBe("/settings/runtime-policies");
    expect(panelPath("not-registered")).toBe("/overview");
  });

  test("gives every registered panel one unique canonical route", () => {
    const routes = registeredPanelRoutes();
    expect(new Set(routes.map((route) => route.panelId)).size).toBe(routes.length);
    expect(new Set(routes.map((route) => route.path)).size).toBe(routes.length);
    expect(routes.every((route) => /^\/[a-z0-9]+(?:[/-][a-z0-9]+)*$/.test(route.path))).toBe(true);
  });

  test("builds path segments without spaces or underscores", () => {
    expect(routeHref("verticals", { segments: ["Change Safety"] })).toBe(
      "/verticals/change-safety",
    );
    expect(routeHref("operating-outcomes", { segments: ["human_touchpoints"] })).toBe(
      "/operating-outcomes/human-touchpoints",
    );
  });

  test("parses detail routes and query filters", () => {
    const route = parseConsoleRoute("/trust-routing/t2", "?window=30d");
    expect(route.panelId).toBe("trust-routing");
    expect(route.matched).toBe(true);
    expect(route.canonicalPathname).toBe("/trust-routing/t2");
    expect(route.segments).toEqual(["t2"]);
    expect(route.search.get("window")).toBe("30d");
  });

  test("round-trips Overview analytical routes with preserved filters", () => {
    const href = routeHref("control-assurance", {
      params: { guard: "false_negative", window: "30d" },
    });
    const url = new URL(href, "https://example.com");
    const route = parseConsoleRoute(url.pathname, url.search);
    expect(route.panelId).toBe("control-assurance");
    expect(route.search.get("guard")).toBe("false_negative");
    expect(route.search.get("window")).toBe("30d");
  });

  test("preserves opaque Process identifiers during canonicalization", () => {
    const route = parseConsoleRoute("/processes/Run_A");
    expect(route.canonicalPathname).toBe("/processes/Run_A");
    expect(route.segments).toEqual(["Run_A"]);
  });

  test("preserves exact ontology declaration identities during canonicalization", () => {
    const objectType = parseConsoleRoute("/ontology/object-types/Decision");
    const release = parseConsoleRoute(`/ontology/releases/sha256:${"a".repeat(64)}`);

    expect(objectType.canonicalPathname).toBe("/ontology/object-types/Decision");
    expect(objectType.segments).toEqual(["object-types", "Decision"]);
    expect(release.canonicalPathname).toBe(`/ontology/releases/sha256%3A${"a".repeat(64)}`);
    expect(release.segments).toEqual(["releases", `sha256:${"a".repeat(64)}`]);
  });

  test("matches nested Settings routes by their longest registered prefix", () => {
    const route = parseConsoleRoute("/settings/iam/users", "?role=Owner");
    expect(route.panelId).toBe("settings-iam");
    expect(route.matched).toBe(true);
    expect(route.canonicalPathname).toBe("/settings/iam/users");
    expect(route.segments).toEqual(["users"]);
    expect(route.search.get("role")).toBe("Owner");
  });

  test("keeps transient Settings navigation off the browser URL", () => {
    const pushState = vi.fn();
    vi.stubGlobal("window", {
      location: {
        origin: "https://example.com",
        pathname: "/overview",
        search: "?window=30d",
      },
      history: { pushState, replaceState: vi.fn(), state: null },
      dispatchEvent: vi.fn(),
      scrollTo: vi.fn(),
    });

    try {
      openTransientSettingsRoute();
      expect(hasTransientRoute()).toBe(true);
      expect(currentRoute().panelId).toBe("settings-general");
      expect(window.location.pathname).toBe("/overview");

      navigate("/settings/models");
      expect(currentRoute().panelId).toBe("settings-models");
      expect(window.location.pathname).toBe("/overview");
      expect(pushState).not.toHaveBeenCalled();

      closeTransientRoute();
      expect(hasTransientRoute()).toBe(false);
      expect(currentRoute().panelId).toBe("dashboard");
      expect(currentRoute().search.get("window")).toBe("30d");
    } finally {
      closeTransientRoute();
      vi.unstubAllGlobals();
    }
  });

  test("preserves overlay history state and emits lightweight URL-state updates", () => {
    const pushState = vi.fn();
    const replaceState = vi.fn();
    const dispatchEvent = vi.fn();
    const marker = { fdaiAgentRolesOverlay: true };
    vi.stubGlobal("window", {
      location: {
        origin: "https://example.com",
        pathname: "/agent-activity",
        search: "?view=waterfall",
      },
      history: { pushState, replaceState, state: marker },
      dispatchEvent,
      scrollTo: vi.fn(),
    });
    try {
      navigate("/agent-activity?view=waterfall&roles=1", false, marker);
      expect(pushState).toHaveBeenCalledWith(
        marker,
        "",
        "/agent-activity?view=waterfall&roles=1",
      );

      pushRouteState("/agent-activity?view=waterfall&roles=1", marker);
      expect(pushState).toHaveBeenLastCalledWith(
        marker,
        "",
        "/agent-activity?view=waterfall&roles=1",
      );
      expect(dispatchEvent).toHaveBeenCalledWith(expect.objectContaining({
        type: ROUTE_STATE_EVENT,
      }));

      replaceRouteState("/agent-activity?view=waterfall&q=approval#roles");
      expect(replaceState).toHaveBeenCalledWith(
        marker,
        "",
        "/agent-activity?view=waterfall&q=approval#roles",
      );
      expect(dispatchEvent).toHaveBeenCalledWith(expect.objectContaining({
        type: ROUTE_STATE_EVENT,
      }));

      pushRouteState("/agent-activity?view=waterfall#timeline", marker);
      expect(pushState).toHaveBeenLastCalledWith(
        marker,
        "",
        "/agent-activity?view=waterfall#timeline",
      );
    } finally {
      vi.unstubAllGlobals();
    }
  });

  test("rejects a non-Settings transient route", () => {
    vi.stubGlobal("window", {
      location: { origin: "https://example.com", pathname: "/overview", search: "" },
      dispatchEvent: vi.fn(),
    });
    try {
      expect(() => openTransientSettingsRoute("/incidents")).toThrow(
        "Transient Settings route MUST target a Settings panel",
      );
    } finally {
      vi.unstubAllGlobals();
    }
  });

  test("matches Knowledge and provider routes", () => {
    expect(parseConsoleRoute("/knowledge").panelId).toBe("knowledge");
    expect(parseConsoleRoute("/github").panelId).toBe("github");
    expect(parseConsoleRoute("/gitlab").panelId).toBe("gitlab");
    expect(parseConsoleRoute("/azure-devops").panelId).toBe("azure-devops");
  });

  test("keeps the legacy Settings URL as a canonical General alias", () => {
    const route = parseConsoleRoute("/settings");
    expect(route.panelId).toBe("settings-general");
    expect(route.matched).toBe(true);
    expect(route.canonicalPathname).toBe("/settings/general");
    expect(route.segments).toEqual([]);
  });

  test("keeps the legacy Handover URL as an Agent oversight alias", () => {
    const route = parseConsoleRoute("/handover");
    expect(route.panelId).toBe("handover");
    expect(route.matched).toBe(true);
    expect(route.canonicalPathname).toBe("/agent-oversight");
    expect(route.segments).toEqual([]);
  });

  test("canonicalizes the former nested Scheduler Runs route", () => {
    const route = parseConsoleRoute("/processes/scheduler-runs", "?task_id=inventory");
    expect(route.panelId).toBe("scheduler-runs");
    expect(route.matched).toBe(true);
    expect(route.canonicalPathname).toBe("/scheduler-runs");
    expect(route.search.get("task_id")).toBe("inventory");
  });

  test("marks unknown and root paths for canonical Overview replacement", () => {
    for (const pathname of ["/", "/typo", "/typo/detail"]) {
      const route = parseConsoleRoute(pathname);
      expect(route.panelId).toBe("dashboard");
      expect(route.matched).toBe(false);
      expect(route.canonicalPathname).toBe("/overview");
      expect(route.segments).toEqual([]);
    }
  });

  test("treats malformed percent-encoded segments as unmatched", () => {
      const route = parseConsoleRoute("/settings/iam/%E0%A4%A");
      expect(route.matched).toBe(false);
      expect(route.panelId).toBe("dashboard");
      expect(route.segments).toEqual([]);
    });

  test("migrates legacy hash bookmarks", () => {
    expect(legacyHashHref("#/dashboard")).toBe("/overview");
    expect(legacyHashHref("#%2Fhil-queue")).toBe("/approvals");
    expect(legacyHashHref("#/audit?correlation=corr-1")).toBe(
      "/audit?correlation=corr-1",
    );
    expect(legacyHashHref("#/skills")).toBe("/skills");
    expect(legacyHashHref("#/automation-blueprints")).toBe("/automation-blueprints");
    expect(legacyHashHref("#/conversation-search")).toBe("/conversation-search");
    expect(legacyHashHref("#/context-selection-comparisons")).toBe(
      "/context-selection-comparisons",
    );
    expect(legacyHashHref("#/knowledge")).toBe("/knowledge");
    expect(legacyHashHref("#/github")).toBe("/github");
    expect(legacyHashHref("#/gitlab")).toBe("/gitlab");
    expect(legacyHashHref("#/azure-devops")).toBe("/azure-devops");
  });

  test("preserves MSAL response and unknown hashes", () => {
    expect(legacyHashHref("#code=authorization-code&state=request-state")).toBeNull();
    expect(legacyHashHref("#error=access_denied&state=request-state")).toBeNull();
    expect(legacyHashHref("#custom-fragment")).toBeNull();
  });

  test("does not canonicalize an unmatched callback route while a hash is present", () => {
    const callbackRoute = parseConsoleRoute("/");
    expect(shouldReplaceUnmatchedRoute(callbackRoute, "#code=value&state=value")).toBe(false);
    expect(shouldReplaceUnmatchedRoute(callbackRoute, "")).toBe(true);
  });
  test("resolves capability and onboarding panels", () => {
    expect(parseConsoleRoute("/capabilities").panelId).toBe("capabilities");
    expect(parseConsoleRoute("/onboarding").panelId).toBe("onboarding");
  });

  test("resets scroll only when navigation changes the pathname", () => {
    expect(shouldResetScroll("/agents", "/agent-activity")).toBe(true);
    expect(shouldResetScroll("/agent-activity", "/agent-activity/")).toBe(false);
    expect(shouldResetScroll("/agent-activity", "/agent-activity")).toBe(false);
  });

  test("resets the shell-owned primary content scroller", () => {
    const scrollTo = vi.fn();
    resetConsoleScroll({
      querySelector: (selector) => selector === ".shell-body > main" ? { scrollTo } : null,
    });
    expect(scrollTo).toHaveBeenCalledWith({ top: 0, left: 0, behavior: "auto" });
  });

  test("falls back to Overview for disabled panels and path aliases when a Stencil filter is active", () => {
    vi.stubEnv(
      "VITE_STENCIL_ENABLED_PANELS",
      "dashboard,live,incidents,audit,settings-general,settings-integrations",
    );
    try {
      expect(panelPath("live")).toBe("/live");
      expect(panelPath("settings-integrations")).toBe("/settings/integrations");
      expect(panelPath("hil-queue")).toBe("/overview");
      expect(panelPath("settings-iam")).toBe("/overview");
      expect(routeHref("operating-outcomes", { segments: ["auto-resolution"] })).toBe("/overview");
      expect(routeHref("dashboard-v2", { params: { data: "sample" } })).toBe(
        "/overview?data=sample",
      );
      expect(parseConsoleRoute("/handover")).toMatchObject({
        panelId: "dashboard",
        matched: false,
        canonicalPathname: "/overview",
      });
      expect(parseConsoleRoute("/approvals")).toMatchObject({
        panelId: "dashboard",
        matched: false,
        canonicalPathname: "/overview",
      });
      expect(legacyHashHref("#/hil-queue")).toBeNull();
      expect(legacyHashHref("#/dashboard")).toBe("/overview");

      // H40 & H41: openTransientSettingsRoute falls back to settings-general for disabled settings tabs,
      // and navigate normalizes disabled panel paths to /overview.
      const pushState = vi.fn();
      vi.stubGlobal("window", {
        location: { origin: "https://example.com", pathname: "/overview", search: "" },
        history: { pushState, replaceState: vi.fn(), state: null },
        dispatchEvent: vi.fn(),
        scrollTo: vi.fn(),
      });
      openTransientSettingsRoute("/settings/models");
      expect(currentRoute().panelId).toBe("settings-general");
      closeTransientRoute();

      navigate("/aks-commerce?data=sample");
      expect(pushState).toHaveBeenCalledWith(null, "", "/overview?data=sample");
    } finally {
      closeTransientRoute();
      vi.unstubAllGlobals();
      vi.unstubAllEnvs();
    }
  });
});
