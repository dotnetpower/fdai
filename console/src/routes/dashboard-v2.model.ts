// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { resourceColorTokenOf, resourceTypeLabelOf } from "../components/architecture-map.model";
import { ARCHITECTURE_RESOURCE_ABBREVIATIONS } from "../components/architecture-resource-abbreviations";
import { isRfc3339Timestamp } from "../time-format";
import { isOperationalResourceType } from "../resource-presentation";
import {
  selectRecordedStateFact,
  type RecordedResourceStates,
  type RecordedStateAxis,
  type RecordedStateFact,
} from "../recorded-resource-state";

export type DashboardLens = "resource" | "operation" | "provisioning" | "serving" | "availability" | "observation";
export type DashboardView = "honeycomb" | "list" | "groups";
export type DashboardState = "running" | "stopped" | "deallocated" | "transitioning" | "unknown" | "not-applicable" | "not-provided" | "fresh" | "stale" | "enabled" | "disabled" | "active" | "online" | "offline" | "ready" | "paused" | "succeeded" | "failed" | "available" | "degraded" | "unavailable" | "serving" | "observed" | "completed" | "attached" | "reserved" | "unattached" | "approved" | "rejected" | "connected" | "disconnected" | "verified" | "normal" | "limited" | "recorded";
export type DashboardTone = "active" | "neutral" | "attention" | "unknown" | "na" | "negative";

export interface DashboardResource {
  readonly id: string;
  readonly name: string;
  readonly type: string;
  readonly status: string;
  readonly parentId: string | null;
  readonly group: string | null;
  readonly groupLabel: string | null;
  readonly subscription: string | null;
  readonly subscriptionLabel: string | null;
  readonly observedAt: string | null;
  readonly states?: RecordedResourceStates;
}

export interface DashboardSnapshot {
  readonly id: string | null;
  readonly ontologyGeneration?: string;
  readonly ontologyManifestDigest?: string;
  readonly invalidationWatermark?: number | null;
  readonly at: string;
  readonly source: string | null;
  readonly scope: string | null;
  readonly freshness: "fresh" | "stale" | "unknown";
  readonly observationKind: "OBSERVED" | "EXPECTED" | null;
  readonly truncated: boolean;
  readonly limitations: readonly string[];
  readonly resources: readonly DashboardResource[];
  readonly excludedContainers: number;
  readonly excludedAuthorization: number;
  readonly pendingChanges: number | null;
  readonly recordedStates?: boolean;
  readonly totalCount?: number;
}

export const STATE_STYLE: Readonly<Record<DashboardState, { readonly tone: DashboardTone; readonly symbol: string }>> = {
  running: { tone: "active", symbol: ">" },
  stopped: { tone: "negative", symbol: "II" },
  deallocated: { tone: "negative", symbol: "D" },
  transitioning: { tone: "attention", symbol: "~" },
  unknown: { tone: "attention", symbol: "?" },
  "not-applicable": { tone: "na", symbol: "-" },
  "not-provided": { tone: "na", symbol: "N" },
  fresh: { tone: "active", symbol: "+" },
  stale: { tone: "attention", symbol: "~" },
  enabled: { tone: "active", symbol: "E" }, disabled: { tone: "negative", symbol: "D" },
  active: { tone: "active", symbol: "A" }, online: { tone: "active", symbol: "O" },
  offline: { tone: "negative", symbol: "O" }, ready: { tone: "active", symbol: "R" },
  paused: { tone: "attention", symbol: "II" }, succeeded: { tone: "active", symbol: "+" },
  failed: { tone: "negative", symbol: "X" }, available: { tone: "active", symbol: "+" },
  degraded: { tone: "attention", symbol: "!" }, unavailable: { tone: "negative", symbol: "X" },
  serving: { tone: "active", symbol: ">" },
  observed: { tone: "active", symbol: "+" },
  completed: { tone: "active", symbol: "C" },
  attached: { tone: "active", symbol: "A" },
  reserved: { tone: "active", symbol: "R" },
  unattached: { tone: "attention", symbol: "!" },
  approved: { tone: "active", symbol: "+" },
  rejected: { tone: "negative", symbol: "X" },
  connected: { tone: "active", symbol: "+" },
  disconnected: { tone: "negative", symbol: "X" },
  verified: { tone: "active", symbol: "+" },
  normal: { tone: "active", symbol: "+" },
  limited: { tone: "attention", symbol: "!" },
  recorded: { tone: "neutral", symbol: "=" },
};

function record(value: unknown, label: string): Record<string, unknown> {
  if (value === null || typeof value !== "object" || Array.isArray(value)) throw new Error(`Invalid inventory ${label}`);
  return value as Record<string, unknown>;
}

function text(value: unknown, label: string): string {
  if (typeof value !== "string" || !value.trim() || value.length > 4096) throw new Error(`Invalid inventory ${label}`);
  return value;
}

function optionalText(value: unknown, label: string): string | null {
  return value === null || value === undefined ? null : text(value, label);
}

function timestamp(value: unknown, label: string): string {
  const result = text(value, label);
  if (!isRfc3339Timestamp(result)) throw new Error(`Invalid inventory ${label}`);
  return result;
}

function strings(value: unknown, label: string): readonly string[] {
  if (value === undefined) return [];
  if (!Array.isArray(value) || value.length > 1000) throw new Error(`Invalid inventory ${label}`);
  return value.map((entry) => text(entry, label));
}

/** Decodes only display-safe fields of the existing authenticated inventory projection. */
export function decodeDashboardSnapshot(value: unknown): DashboardSnapshot {
  const payload = record(value, "projection");
  if ([payload.execution_authority, payload.mutation_authority].some((field) => field !== undefined && field !== false)) throw new Error("Inventory projection cannot grant authority");
  const freshness = payload.freshness;
  if (freshness !== "fresh" && freshness !== "stale" && freshness !== "unknown") throw new Error("Invalid inventory freshness");
  if (typeof payload.truncated !== "boolean") throw new Error("Invalid inventory truncation");
  const kind = typeof payload.observation_kind === "string" ? payload.observation_kind.toUpperCase() : payload.observation_kind;
  if (kind !== undefined && kind !== null && kind !== "OBSERVED" && kind !== "EXPECTED") throw new Error("Invalid inventory observation kind");
  if (!Array.isArray(payload.resources) || payload.resources.length > 20000) throw new Error("Inventory projection exceeds the 20000-record client boundary");
  const rows = payload.resources.map((value) => {
    const row = record(value, "resource");
    return {
      id: text(row.id, "resource id"),
      name: text(row.name, "resource name"),
      type: text(row.type, "resource type"),
      status: optionalText(row.status, "resource status") ?? "",
      parentId: optionalText(row.parent_id, "parent id"),
      observedAt: row.last_seen === undefined || row.last_seen === null ? null : timestamp(row.last_seen, "last seen"),
    };
  });
  const byId = new Map(rows.map((row) => [row.id, row]));
  if (byId.size !== rows.length) throw new Error("Inventory projection contains duplicate resource ids");
  const containers = new Set(["subscription", "resource-group"]);
  const resources = rows.filter((row) => !containers.has(row.type) && isOperationalResourceType(row.type)).map((row): DashboardResource => {
    let group: (typeof rows)[number] | undefined;
    let subscription: (typeof rows)[number] | undefined;
    const visited = new Set([row.id]);
    let parent = row.parentId;
    while (parent !== null) {
      if (visited.has(parent)) throw new Error("Inventory projection contains a parent cycle");
      if (visited.size > 16) throw new Error("Inventory projection exceeds the parent depth boundary");
      visited.add(parent);
      const ancestor = byId.get(parent);
      if (ancestor === undefined) break;
      if (ancestor.type === "resource-group" && group === undefined) group = ancestor;
      if (ancestor.type === "subscription") subscription = ancestor;
      parent = ancestor.parentId;
    }
    return { ...row, group: group?.id ?? null, groupLabel: group?.name ?? null, subscription: subscription?.id ?? null, subscriptionLabel: subscription?.name ?? null };
  });
  const realtime = payload.realtime === undefined || payload.realtime === null ? null : record(payload.realtime, "realtime metadata");
  const pending = realtime?.pending_changes;
  if (pending !== undefined && (typeof pending !== "number" || !Number.isSafeInteger(pending) || pending < 0)) throw new Error("Invalid inventory pending count");
  return {
    id: optionalText(payload.snapshot_id, "snapshot id"),
    at: timestamp(payload.snapshot_at, "snapshot time"),
    source: optionalText(payload.source, "source"),
    scope: optionalText(payload.scope, "scope") ?? optionalText(payload.active_view, "active view"),
    freshness,
    observationKind: kind ?? null,
    truncated: payload.truncated,
    limitations: [...strings(payload.truncation_reasons, "truncation reasons"), ...strings(payload.coverage_gaps, "coverage gaps"), ...(payload.degraded === true ? ["source_degraded"] : [])],
    resources,
    excludedContainers: rows.filter((row) => containers.has(row.type)).length,
    excludedAuthorization: rows.filter((row) => !isOperationalResourceType(row.type)).length,
    pendingChanges: typeof pending === "number" ? pending : null,
  };
}

const PRESENCE_ONLY_RESOURCE_TYPES = new Set([
  "managed-identity",
  "action-group",
  "anomaly-alert-rule",
]);

function isManagedIdentityPresenceOnly(resource: DashboardResource): boolean {
  const states = resource.states;
  return PRESENCE_ONLY_RESOURCE_TYPES.has(resource.type)
    && states !== undefined
    && states.operational.value === null
    && states.operational.reason === "state_not_applicable"
    && states.provisioning.value === null
    && states.provisioning.reason === "state_not_recorded"
    && states.availability.value === null
    && states.availability.reason === "provider_availability_state_not_exposed"
    && (states.serving === undefined || states.serving.value === null);
}

function hasQualifiedGenerationPresence(snapshot: DashboardSnapshot): boolean {
  return snapshot.recordedStates === true
    && snapshot.id !== null
    && snapshot.source === "inventory_snapshot_resource"
    && snapshot.freshness !== "stale"
    && !snapshot.truncated
    && snapshot.limitations.length === 0;
}

/** Never equates provisioning success or generic health labels with running or availability. */
export function dashboardResourceState(resource: DashboardResource, snapshot: DashboardSnapshot, lens: DashboardLens): DashboardState {
  if (resource.states) {
    if ((lens === "resource" || lens === "observation") && isManagedIdentityPresenceOnly(resource)) {
      if (!hasQualifiedGenerationPresence(snapshot)) return "unknown";
      return lens === "observation" ? "fresh" : "observed";
    }
    const fact = dashboardStateFact(resource, lens);
    if (fact === null) return lens === "serving" ? "not-applicable" : "unknown";
    if (lens === "observation") return fact.freshness === "fresh" ? "fresh" : fact.freshness === "stale" ? "stale" : "unknown";
    if (fact.value === null) {
      if (fact.reason === "state_not_applicable") return "not-applicable";
      if (
        fact.reason === "provider_operational_state_not_exposed"
        || fact.reason === "provider_availability_state_not_exposed"
      ) return "not-provided";
      return "unknown";
    }
    if (fact.freshness === "stale") return "stale";
    if (
      fact.freshness !== "fresh"
      || fact.completeness !== 1
      || fact.conflicts.length > 0
      || fact.reason !== null
    ) return "unknown";
    const raw = fact.value.trim().toLowerCase().replace(/^powerstate\//, "");
    if (lens === "resource" && raw === "unknown") return "recorded";
    if (["starting", "stopping", "deallocating", "updating", "creating", "deleting", "pending", "inprogress"].includes(raw)) return "transitioning";
    if (["canceled", "cancelled", "timedout"].includes(raw)) return "failed";
    return Object.hasOwn(STATE_STYLE, raw) ? raw as DashboardState : "recorded";
  }
  if (lens === "provisioning") return "unknown";
  if (lens === "serving") return "not-applicable";
  if (lens === "availability") return "unknown";
  const observed = snapshot.observationKind === "OBSERVED" && snapshot.id !== null && snapshot.source !== null;
  if (lens === "observation") return observed ? snapshot.freshness : "unknown";
  const status = resource.status.trim().toLowerCase().replace(/^powerstate\//, "");
  if (snapshot.freshness !== "fresh" || !observed || (snapshot.pendingChanges ?? 0) > 0) return "unknown";
  if (status === "not-applicable") return "not-applicable";
  if (status === "running" || status === "stopped" || status === "deallocated") return status;
  if (["starting", "stopping", "deallocating"].includes(status)) return "transitioning";
  return "unknown";
}

function dashboardRepresentativeStateFact(
  states: RecordedResourceStates,
): { readonly axis: RecordedStateAxis; readonly fact: RecordedStateFact } {
  if (states.operational.value !== null) {
    return { axis: "operational", fact: states.operational };
  }
  const operationCanFallBack = states.operational.reason === "state_not_applicable"
    || states.operational.reason === "provider_operational_state_not_exposed";
  if (!operationCanFallBack) {
    return { axis: "operational", fact: states.operational };
  }
  for (const axis of ["serving", "availability", "provisioning"] as const) {
    const fact = states[axis];
    if (
      fact?.value !== null
      && fact?.value !== undefined
      && !(
        axis === "availability"
        && fact.value.trim().toLowerCase() === "unknown"
        && states.provisioning.value !== null
      )
    ) return { axis, fact };
  }
  return selectRecordedStateFact(states);
}

export interface DashboardFallbackPresentation {
  readonly state: DashboardState;
  readonly tone: "active" | "negative" | "attention";
  readonly axis: RecordedStateAxis | null;
}

/** Surfaces the verified representative state tone when a single-axis lens is N or -. */
export function dashboardFallbackPresentation(
  resource: DashboardResource,
  snapshot: DashboardSnapshot,
  lens: DashboardLens,
): DashboardFallbackPresentation | null {
  if (lens === "resource" || lens === "observation") return null;
  const current = dashboardResourceState(resource, snapshot, lens);
  if (current !== "not-provided" && current !== "not-applicable") return null;
  const representative = dashboardResourceState(resource, snapshot, "resource");
  const tone = STATE_STYLE[representative].tone;
  if (tone !== "active" && tone !== "negative" && tone !== "attention") return null;
  return {
    state: representative,
    tone,
    axis: dashboardStateAxis(resource, "resource"),
  };
}

export function dashboardStateFact(resource: DashboardResource, lens: DashboardLens): RecordedStateFact | null {
  if (!resource.states) return null;
  if (lens === "resource" && isManagedIdentityPresenceOnly(resource)) return null;
  if (lens === "resource") return dashboardRepresentativeStateFact(resource.states).fact;
  if (lens === "observation") return selectRecordedStateFact(resource.states).fact;
  if (lens === "operation") return resource.states.operational;
  return resource.states[lens] ?? null;
}

export function dashboardStateAxis(
  resource: DashboardResource,
  lens: DashboardLens,
): RecordedStateAxis | null {
  if (!resource.states) return null;
  if (lens === "resource" && isManagedIdentityPresenceOnly(resource)) return null;
  if (lens === "resource") {
    return dashboardRepresentativeStateFact(resource.states).axis;
  }
  if (lens === "observation") {
    return selectRecordedStateFact(resource.states).axis;
  }
  if (lens === "operation") return "operational";
  return lens;
}

export type DashboardUnknownReason =
  | "missingProvenance"
  | "oldSnapshot"
  | "pendingChanges"
  | "noState"
  | "unclassifiedState"
  | "resourceTypeUnclassified"
  | "stateNotRecorded"
  | "stateSourceNotRecorded"
  | "stateApplicabilityUnknown"
  | "stateMetadataNotRecorded"
  | "stateMetadataInvalid"
  | "stateAfterCutoff";

export function dashboardUnknownReason(
  resource: DashboardResource,
  snapshot: DashboardSnapshot,
): DashboardUnknownReason | null {
  if (dashboardResourceState(resource, snapshot, "operation") !== "unknown") return null;
  if (resource.states) {
    const fact = resource.states.operational;
    if (fact.value !== null) return null;
    if (fact.reason === "resource_type_unclassified") return "resourceTypeUnclassified";
    if (fact.reason === "state_source_not_recorded") return "stateSourceNotRecorded";
    if (fact.reason === "state_applicability_unknown") return "stateApplicabilityUnknown";
    if (fact.reason === "state_metadata_not_recorded") return "stateMetadataNotRecorded";
    if (fact.reason === "state_metadata_invalid") return "stateMetadataInvalid";
    if (fact.reason === "state_after_cutoff") return "stateAfterCutoff";
    return fact.reason === "state_not_recorded" ? "stateNotRecorded" : "noState";
  }
  if (snapshot.observationKind !== "OBSERVED" || snapshot.id === null || snapshot.source === null) return "missingProvenance";
  if ((snapshot.pendingChanges ?? 0) > 0) return "pendingChanges";
  if (snapshot.freshness !== "fresh") return "oldSnapshot";
  return !resource.status || resource.status.toLowerCase() === "unknown" ? "noState" : "unclassifiedState";
}

export function dashboardUnknownCounts(
  resources: readonly DashboardResource[],
  snapshot: DashboardSnapshot,
): ReadonlyMap<DashboardUnknownReason, number> {
  const result = new Map<DashboardUnknownReason, number>();
  for (const resource of resources) {
    const reason = dashboardUnknownReason(resource, snapshot);
    if (reason !== null) result.set(reason, (result.get(reason) ?? 0) + 1);
  }
  return result;
}

export function dashboardTypeLabel(resource: DashboardResource): string {
  const label = resourceTypeLabelOf(resource);
  return resourceColorTokenOf(resource) === "generic" ? resource.type : label;
}

/** Match the CSS pitch and half-column stagger; density never changes resource identities. */
export function dashboardMapColumns(width: number, density: "dense" | "comfortable"): number {
  const pitch = density === "dense" ? 26 : 56;
  const padding = density === "dense" ? 19 : 32;
  return Math.max(1, Math.min(34, Math.floor((width - padding) / pitch)));
}

export function dashboardTypeKeywords(type: string): readonly string[] {
  const aliases: Readonly<Record<string, string>> = ARCHITECTURE_RESOURCE_ABBREVIATIONS;
  return aliases[type] ? [type, aliases[type]] : [type];
}

export interface DashboardFilters {
  readonly subscription: string;
  readonly group: string | null;
  readonly type: string;
  readonly query: string;
  readonly status: DashboardState | "known" | "";
}

export const EMPTY_DASHBOARD_FILTERS: DashboardFilters = { subscription: "", group: "", type: "", query: "", status: "" };

export function dashboardStatusFilter(value: string | null): DashboardFilters["status"] {
  return value === "known" || (value !== null && Object.hasOwn(STATE_STYLE, value))
    ? value as DashboardFilters["status"] : "";
}

export function dashboardLens(
  value: string | null,
  hasServing = true,
  state: string | null = null,
): DashboardLens {
  if (value === "serving" && !hasServing) return "resource";
  if (
    value === "resource"
    || value === "operation"
    || value === "provisioning"
    || value === "serving"
    || value === "availability"
    || value === "observation"
  ) {
    return value;
  }
  if (state === "known" || state === "not-provided" || state === "not-applicable") {
    return "operation";
  }
  return "resource";
}

const TONE_PRIORITY: Readonly<Record<DashboardTone, number>> = {
  negative: 0,
  attention: 1,
  active: 2,
  neutral: 3,
  unknown: 4,
  na: 5,
};

/** Orders state filter chips by operational severity first, then descending count. */
export function dashboardLegendEntries(
  counts: ReadonlyMap<DashboardState, number>,
): readonly [DashboardState, number][] {
  return [...counts.entries()].sort(([leftState, leftCount], [rightState, rightCount]) => {
    const leftTone = TONE_PRIORITY[STATE_STYLE[leftState].tone];
    const rightTone = TONE_PRIORITY[STATE_STYLE[rightState].tone];
    if (leftTone !== rightTone) return leftTone - rightTone;
    if (leftCount !== rightCount) return rightCount - leftCount;
    return leftState.localeCompare(rightState);
  });
}

export type DashboardHighlightGuideKey =
  | DashboardUnknownReason
  | "checkGuideUnknown"
  | "checkGuideFailed"
  | "checkGuideTransitioning"
  | "checkGuideAttention";

export interface DashboardHighlight {
  readonly resource: DashboardResource;
  readonly lens: DashboardLens;
  readonly state: DashboardState;
  readonly guideKey: DashboardHighlightGuideKey;
  readonly stateCount: number;
}

/** Selects up to maxItems high-priority resources with actionable guidance and state counts. */
export function dashboardAttentionHighlights(
  resources: readonly DashboardResource[],
  snapshot: DashboardSnapshot,
  maxItems = 3,
): readonly DashboardHighlight[] {
  const repCounts = dashboardCounts(resources, snapshot, "resource");
  const opCounts = dashboardCounts(resources, snapshot, "operation");
  const unknownBucket: DashboardHighlight[] = [];
  const failedBucket: DashboardHighlight[] = [];
  const attentionBucket: DashboardHighlight[] = [];

  for (const resource of resources) {
    const repState = dashboardResourceState(resource, snapshot, "resource");
    const opState = dashboardResourceState(resource, snapshot, "operation");
    if (repState === "unknown") {
      unknownBucket.push({
        resource,
        lens: "resource",
        state: "unknown",
        guideKey: dashboardUnknownReason(resource, snapshot) ?? "checkGuideUnknown",
        stateCount: repCounts.get("unknown") ?? 1,
      });
    } else if (
      repState === "failed"
      || repState === "disconnected"
      || repState === "rejected"
      || repState === "unavailable"
    ) {
      failedBucket.push({
        resource,
        lens: "resource",
        state: repState,
        guideKey: "checkGuideFailed",
        stateCount: repCounts.get(repState) ?? 1,
      });
    } else if (opState === "transitioning") {
      attentionBucket.push({
        resource,
        lens: "operation",
        state: "transitioning",
        guideKey: "checkGuideTransitioning",
        stateCount: opCounts.get("transitioning") ?? 1,
      });
    } else if (repState === "degraded" || repState === "unattached" || repState === "limited") {
      attentionBucket.push({
        resource,
        lens: "resource",
        state: repState,
        guideKey: "checkGuideAttention",
        stateCount: repCounts.get(repState) ?? 1,
      });
    }
  }

  const selected: DashboardHighlight[] = [];
  const seen = new Set<string>();
  const buckets = [unknownBucket, failedBucket, attentionBucket];
  for (const bucket of buckets) {
    const first = bucket[0];
    if (first && selected.length < maxItems && !seen.has(first.resource.id)) {
      selected.push(first);
      seen.add(first.resource.id);
    }
  }
  for (const bucket of buckets) {
    for (const item of bucket) {
      if (selected.length >= maxItems) break;
      if (!seen.has(item.resource.id)) {
        selected.push(item);
        seen.add(item.resource.id);
      }
    }
  }
  return selected;
}

export function dashboardScope(resources: readonly DashboardResource[], filters: DashboardFilters, includeType = true): readonly DashboardResource[] {
  const query = filters.query.trim().toLowerCase();
  return resources.filter((resource) =>
    (!filters.subscription || resource.subscription === filters.subscription)
    && (filters.group === "" || resource.group === filters.group)
    && (!includeType || !filters.type || resource.type === filters.type)
    && `${resource.name} ${resource.id}`.toLowerCase().includes(query));
}

export function dashboardCounts(resources: readonly DashboardResource[], snapshot: DashboardSnapshot, lens: DashboardLens): ReadonlyMap<DashboardState, number> {
  const result = new Map<DashboardState, number>();
  for (const resource of resources) {
    const key = dashboardResourceState(resource, snapshot, lens);
    result.set(key, (result.get(key) ?? 0) + 1);
  }
  return result;
}

export function dashboardStateMatchesFilter(
  resource: DashboardResource,
  snapshot: DashboardSnapshot,
  lens: DashboardLens,
  filter: DashboardFilters["status"],
): boolean {
  const state = dashboardResourceState(resource, snapshot, lens);
  return !filter || (
    filter === "known"
      ? state !== "unknown"
        && state !== "stale"
        && state !== "not-applicable"
        && state !== "not-provided"
      : state === filter
  );
}

export function dashboardServingRecordedCount(
  resources: readonly DashboardResource[],
): number {
  return resources.filter(
    (resource) => resource.states?.serving?.value != null
      && resource.states.serving.freshness === "fresh",
  ).length;
}
