// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// A small path-based router for the operator screens listed in `Route`. No history library: the
// Hub UI is intentionally small, and Preact's built-in state plus `history.pushState` cover it
// without extra dependencies. `navigation.ts` names each screen and holds the sidebar model.

export type Route =
  | { kind: "installations" }
  | { kind: "installation"; installationId: string }
  | { kind: "plan"; installationId: string; planId: string }
  | { kind: "deploy" }
  | { kind: "enrollments" }
  | { kind: "enrollment"; installationId: string }
  | { kind: "catalog" }
  | { kind: "updates" }
  | { kind: "releases" }
  | { kind: "configurations" }
  | { kind: "confirmations" }
  | { kind: "bundle-import" }
  | { kind: "commands" }
  | { kind: "audit" }
  | { kind: "not-found"; path: string };

export function parseRoute(pathname: string): Route {
  const cleanPath = pathname.split("?")[0] ?? pathname;
  const segments = cleanPath.split("/").filter(Boolean);
  if (segments.length === 0) return { kind: "installations" };
  if (segments.length === 1 && segments[0] === "deploy") return { kind: "deploy" };
  if (segments.length === 1 && (segments[0] === "catalog" || segments[0] === "release-hub")) return { kind: "catalog" };
  if (segments.length === 1 && segments[0] === "updates") return { kind: "updates" };
  if (segments.length === 1 && (segments[0] === "available-releases" || segments[0] === "releases")) return { kind: "releases" };
  if (segments.length === 1 && (segments[0] === "configuration-packages" || segments[0] === "configurations")) return { kind: "configurations" };
  if (segments.length === 1 && segments[0] === "confirmations") return { kind: "confirmations" };
  if (segments.length === 1 && segments[0] === "bundle-import") return { kind: "bundle-import" };
  if (segments.length === 1 && segments[0] === "commands") return { kind: "commands" };
  if (segments.length === 1 && segments[0] === "audit") return { kind: "audit" };
  if (segments[0] === "installations") {
    if (segments.length === 1) return { kind: "installations" };
    if (segments.length === 2) return { kind: "installation", installationId: segments[1]! };
    if (segments.length === 4 && segments[2] === "plans") {
      return { kind: "plan", installationId: segments[1]!, planId: segments[3]! };
    }
  }
  if (segments[0] === "enrollments") {
    if (segments.length === 1) return { kind: "enrollments" };
    if (segments.length === 2) return { kind: "enrollment", installationId: segments[1]! };
  }
  return { kind: "not-found", path: pathname };
}

export function installationsPath(): string {
  return "/installations";
}

export function deployPath(params?: {
  mode?: "bootstrap" | "upgrade" | "enroll" | "offline" | undefined;
  release?: string | undefined;
  channel?: string | undefined;
  installation?: string | undefined;
  rg?: string | undefined;
  /** Opens the agent section of the connect page. */
  agent?: boolean | undefined;
}): string {
  if (!params) return "/deploy";
  const qs = new URLSearchParams();
  if (params.mode) qs.set("mode", params.mode);
  if (params.release) qs.set("release", params.release);
  if (params.channel) qs.set("channel", params.channel);
  if (params.installation) qs.set("installation", params.installation);
  if (params.rg) qs.set("rg", params.rg);
  if (params.agent) qs.set("agent", "1");
  const encoded = qs.toString();
  return encoded ? `/deploy?${encoded}` : "/deploy";
}

export function catalogPath(): string {
  return "/catalog";
}

export function updatesPath(): string {
  return "/updates";
}

export function availableReleasesPath(): string {
  return "/available-releases";
}

export function configurationPackagesPath(): string {
  return "/configuration-packages";
}

export function confirmationsPath(): string {
  return "/confirmations";
}

export function bundleImportPath(): string {
  return "/bundle-import";
}

export function commandsPath(): string {
  return "/commands";
}

export function auditPath(): string {
  return "/audit";
}

export function installationPath(installationId: string): string {
  return `/installations/${encodeURIComponent(installationId)}`;
}

export function planPath(installationId: string, planId: string): string {
  return `/installations/${encodeURIComponent(installationId)}/plans/${encodeURIComponent(planId)}`;
}

export function enrollmentsPath(): string {
  return "/enrollments";
}

export function enrollmentPath(installationId: string): string {
  return `/enrollments/${encodeURIComponent(installationId)}`;
}

const LISTENERS = new Set<() => void>();

/** Push a path (with optional query string) onto history and notify every subscribed router hook. */
export function navigate(path: string): void {
  const current = `${window.location.pathname}${window.location.search}`;
  if (path !== current) {
    window.history.pushState(null, "", path);
  }
  for (const listener of LISTENERS) listener();
}

export function subscribe(listener: () => void): () => void {
  LISTENERS.add(listener);
  window.addEventListener("popstate", listener);
  return () => {
    LISTENERS.delete(listener);
    window.removeEventListener("popstate", listener);
  };
}

export function currentRoute(): Route {
  return parseRoute(window.location.pathname);
}
