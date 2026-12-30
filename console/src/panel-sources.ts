// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import type { ReadDataSourcesPayload, ReadSourceAvailability } from "./api-data-sources";
import { sourceForRoute } from "./api-data-sources";
import { isStencilPanelEnabled } from "./stencil-panels";

const PANEL_SOURCE_ROUTES: Readonly<Record<string, readonly string[]>> = {
  dashboard: ["/kpi", "/finops", "/kpi/promotion-gates", "/kpi/autonomy", "/reports"],
  "dashboard-v2": ["/ontology/instances/states"],
  "operating-outcomes": ["/kpi/autonomy"],
  "control-assurance": ["/kpi/autonomy", "/kpi/promotion-gates", "/hil-queue"],
  verticals: ["/kpi/autonomy", "/reports"],
  "trust-routing": ["/kpi/autonomy"],
  "llm-cost": ["/kpi/llm-cost"],
  "cost-governance": ["/cost-governance/availability"],
  "aks-commerce": ["/aks-commerce/overview"],
  live: ["/live/stream"],
  gpu: ["/live/stream"],
  incidents: ["/incidents"],
  "hil-queue": ["/hil-queue"],
  provision: ["/provision/stream"],
  onboarding: ["/onboarding"],
  "detection-readiness": ["/detection-coverage", "/reports"],
  "alert-quality": ["/alert-quality"],
  processes: ["/views/process"],
  "workflow-apps": ["/views/workflow-apps"],
  "scheduler-runs": ["/scheduler-runs"],
  "automation-blueprints": ["/automation-blueprints"],
  "configuration-baselines": ["/configuration-baselines"],
  github: ["/knowledge/github/sources"],
  "conversation-delivery": ["/conversation-delivery"],
  "background-tasks": ["/background-tasks"],
  agents: ["/incidents", "/agents/stream"],
  pantheon: ["/incidents", "/agents/stream"],
  "agent-activity": ["/audit", "/agents/activity", "/agents/stream"],
  handover: ["/stewardship"],
  architecture: ["/inventory/graph"],
  ontology: ["/ontology/graph"],
  rules: ["/rules"],
  capabilities: ["/capabilities"],
  "promotion-gates": ["/kpi/promotion-gates"],
  "context-selection-comparisons": ["/context-selection-comparisons"],
  "blast-radius": ["/inventory/graph"],
  scope: ["/scope"],
  audit: ["/audit"],
  trace: ["/audit"],
  rca: ["/rca"],
  "browser-evidence": ["/browser-evidence"],
  "forecast-learning": ["/forecast-learning"],
  "assurance-twin": ["/assurance-twin/posture", "/assurance-twin/reviews"],
  "code-security": [
    "/code-security/reviews",
    "/code-security/packs",
    "/code-security/repositories",
    "/code-security/scan-requests",
    "/code-security/worker-status",
    "/code-security/issues",
  ],
  reports: ["/reports", "/reports/registry"],
  "conversation-search": ["/me/conversations/search"],
  "conversation-assurance": ["/conversation-assurance"],
  "scheduled-continuations": ["/me/context"],
  "workflow-builder": ["/workflows/catalog", "/workflows/action-types", "/workflows/definitions", "/python-tasks/capabilities"],
  skills: ["/skills"],
  "settings-general": ["/me/context"],
  "settings-environment": ["/onboarding", "/provision/stream"],
  "settings-models": ["/models/settings"],
  "settings-runtime": ["/runtime/settings"],
  "settings-memory": ["/operator-memory"],
  "settings-iam": ["/iam"],
  "settings-integrations": ["/runtime/settings"],
  "settings-diagnostics": ["/runtime/settings"],
};

const SEPARATE_CLIENT_PANELS = new Set(["documents"]);
const SOURCE_INDEPENDENT_PANELS = new Set([
  "knowledge",
  "gitlab",
  "azure-devops",
  "labs",
]);

export type PanelSourceClassification = "operator-api" | "separate-client" | "independent";

export function panelSourceClassification(panelId: string): PanelSourceClassification | null {
  if (PANEL_SOURCE_ROUTES[panelId] !== undefined) return "operator-api";
  if (SEPARATE_CLIENT_PANELS.has(panelId)) return "separate-client";
  if (SOURCE_INDEPENDENT_PANELS.has(panelId)) return "independent";
  return null;
}

export function panelSourceAvailability(
  panelId: string,
  payload: ReadDataSourcesPayload,
): ReadSourceAvailability | null {
  const routes = PANEL_SOURCE_ROUTES[panelId];
  if (routes === undefined) return null;
  if (!isStencilPanelEnabled(panelId)) return "unavailable";
  const resolved = routes.map((route) => sourceForRoute(payload, route));
  const sources = resolved.filter((source) => source !== null);
  if (sources.some((source) => source.availability === "unavailable" || !source.authoritative)) {
    return "unavailable";
  }
  if (resolved.some((source) => source === null)) return "unknown";
  return sources.every((source) => source.availability === "available")
    ? "available"
    : "unknown";
}
