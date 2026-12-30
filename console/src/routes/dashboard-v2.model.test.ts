// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, test } from "vitest";
import {
  dashboardCounts, dashboardFallbackPresentation, dashboardLens, dashboardMapColumns, dashboardResourceState, dashboardScope, dashboardServingRecordedCount, dashboardStateAxis, dashboardStateMatchesFilter, dashboardStatusFilter, dashboardTypeLabel, dashboardUnknownCounts, dashboardUnknownReason,
  decodeDashboardSnapshot, EMPTY_DASHBOARD_FILTERS, STATE_STYLE,
} from "./dashboard-v2.model";
import en from "./i18n/dashboard-v2.en.json";
import ko from "./i18n/dashboard-v2.ko.json";

const base = {
  snapshot_id: "snapshot-example", snapshot_at: "2026-09-05T03:00:00Z",
  source: "test-inventory", observation_kind: "OBSERVED", freshness: "fresh",
  active_view: "example-workload", truncated: false, coverage_gaps: [],
  resources: [
    { id: "sub", name: "Example subscription", type: "subscription", status: "unknown" },
    { id: "rg", name: "Example group", type: "resource-group", status: "unknown", parent_id: "sub" },
    { id: "vm", name: "Example VM", type: "compute.vm", status: "PowerState/running", parent_id: "rg" },
    { id: "db", name: "Example database", type: "postgresql", status: "Succeeded", parent_id: "rg" },
    { id: "unmapped", name: "Example unmapped", type: "new.provider", status: "Healthy", parent_id: "missing" },
  ],
};

describe("Dashboard v2 inventory projection", () => {
  test("decodes exact returned identities and scope without exposing raw properties", () => {
    const snapshot = decodeDashboardSnapshot({ ...base, resources: base.resources.map((row) => ({ ...row, props: { internal: "not-for-display" } })) });
    expect(snapshot.resources).toHaveLength(3);
    expect(snapshot.excludedContainers).toBe(2);
    expect(snapshot.scope).toBe("example-workload");
    expect(snapshot.resources[0]).toMatchObject({ id: "vm", group: "rg", subscription: "sub", observedAt: null });
    expect(snapshot.resources[2]).toMatchObject({ group: null, subscription: null });
    expect(JSON.stringify(snapshot)).not.toContain("internal");
    expect(dashboardTypeLabel(snapshot.resources[2]!)).toBe("new.provider");
    expect([...dashboardCounts(snapshot.resources, snapshot, "operation")]).toEqual([["running", 1], ["unknown", 2]]);
  });

  test("omits role assignments from every operational collection without changing raw inventory", () => {
    const payload = { ...base, resources: [...base.resources, { id: "assignment", name: "Example grant", type: "authorization.role-assignment", status: "unknown", parent_id: "rg" }] };
    const snapshot = decodeDashboardSnapshot(payload);
    expect(snapshot.resources).toHaveLength(3);
    expect(snapshot.excludedContainers).toBe(2);
    expect(snapshot.excludedAuthorization).toBe(1);
    expect(snapshot.resources.some((resource) => resource.type === "authorization.role-assignment")).toBe(false);
    expect(payload.resources).toHaveLength(6);
    expect([...dashboardCounts(snapshot.resources, snapshot, "operation")]).toEqual([["running", 1], ["unknown", 2]]);
  });

  test("accepts the producer's lowercase observation enum and preserves evidence hold reasons", () => {
    const snapshot = decodeDashboardSnapshot({ ...base, observation_kind: "observed" });
    expect(dashboardResourceState(snapshot.resources[0]!, snapshot, "operation")).toBe("running");
    expect(dashboardUnknownReason(snapshot.resources[1]!, snapshot)).toBe("unclassifiedState");
    const legacy = decodeDashboardSnapshot({ ...base, snapshot_id: undefined, observation_kind: undefined });
    expect(dashboardResourceState(legacy.resources[0]!, legacy, "operation")).toBe("unknown");
    expect(dashboardUnknownReason(legacy.resources[0]!, legacy)).toBe("missingProvenance");
    const stale = decodeDashboardSnapshot({ ...base, observation_kind: "observed", freshness: "stale" });
    expect(dashboardUnknownReason(stale.resources[0]!, stale)).toBe("oldSnapshot");
    const expected = decodeDashboardSnapshot({ ...base, observation_kind: "expected" });
    expect(dashboardResourceState(expected.resources[0]!, expected, "operation")).toBe("unknown");
  });

  test.each(["fresh", "stale", "unknown"])("availability is not inferred from %s source status", (freshness) => {
    const snapshot = decodeDashboardSnapshot({ ...base, freshness });
    expect(snapshot.resources.map((resource) => dashboardResourceState(resource, snapshot, "availability"))).toEqual(["unknown", "unknown", "unknown"]);
    expect(dashboardResourceState(snapshot.resources[0]!, snapshot, "operation")).toBe(freshness === "fresh" ? "running" : "unknown");
    expect(dashboardResourceState(snapshot.resources[0]!, snapshot, "serving")).toBe("not-applicable");
  });

  test.each([
    { observation_kind: "EXPECTED" }, { observation_kind: undefined }, { snapshot_id: null },
    { source: null }, { realtime: { pending_changes: 1 } },
  ])("missing or conflicted observation provenance cannot establish current operation: %j", (metadata) => {
    const snapshot = decodeDashboardSnapshot({ ...base, ...metadata });
    expect(dashboardResourceState(snapshot.resources[0]!, snapshot, "operation")).toBe("unknown");
  });

  test.each([
    { truncated: "false" }, { freshness: {} }, { observation_kind: "maybe" },
    { execution_authority: true }, { mutation_authority: "false" },
    { snapshot_at: "2026-99-31T00:00:00Z" }, { coverage_gaps: [""] },
    { resources: [base.resources[2], base.resources[2]] },
    { resources: [{ ...base.resources[2], parent_id: "vm" }] },
    { realtime: { pending_changes: -1 } },
  ])("rejects malformed projection metadata: %j", (metadata) => {
    expect(() => decodeDashboardSnapshot({ ...base, ...metadata })).toThrow(/inventory/i);
  });

  test("keeps partial and missing state independent of container and page counts", () => {
    const snapshot = decodeDashboardSnapshot({ ...base, truncated: true, truncation_reasons: ["source_limit"] });
    expect(snapshot.truncated).toBe(true);
    expect(snapshot.limitations).toContain("source_limit");
    expect(snapshot.resources[0]!.observedAt).toBeNull();
    expect(dashboardScope(snapshot.resources, { ...EMPTY_DASHBOARD_FILTERS, group: null })).toHaveLength(1);
    expect(dashboardScope(snapshot.resources, { ...EMPTY_DASHBOARD_FILTERS, subscription: "sub", type: "compute.vm", query: "EXAMPLE" })).toHaveLength(1);
    expect(dashboardScope(snapshot.resources, { ...EMPTY_DASHBOARD_FILTERS, type: "none" }, false)).toHaveLength(3);
  });

  test("dense geometry fits its actual pitch and remains bounded", () => {
    for (const width of [290, 480, 640, 790, 1400]) {
      const columns = dashboardMapColumns(width, "dense");
      expect(columns * 26 + 19).toBeLessThanOrEqual(width);
      expect(columns * 14).toBeLessThanOrEqual(476);
      expect(dashboardMapColumns(width, "comfortable") * 56 + 32).toBeLessThanOrEqual(width);
    }
  });

  test("accepts only declared summary-state deep-link filters", () => {
    expect(dashboardStatusFilter("known")).toBe("known");
    expect(dashboardStatusFilter("unknown")).toBe("unknown");
    expect(dashboardStatusFilter("not-provided")).toBe("not-provided");
    expect(dashboardStatusFilter("serving")).toBe("serving");
    expect(dashboardStatusFilter("__proto__")).toBe("");
    expect(dashboardStatusFilter(null)).toBe("");
    expect(dashboardLens("serving")).toBe("serving");
    expect(dashboardLens("serving", false)).toBe("resource");
    expect(dashboardLens("availability")).toBe("availability");
    expect(dashboardLens("invalid")).toBe("resource");
  });

  test("native locale catalogs have matching keys and nonempty readable values", () => {
    expect(Object.keys(ko).sort()).toEqual(Object.keys(en).sort());
    expect(Object.values(en).every(Boolean) && Object.values(ko).every(Boolean)).toBe(true);
    expect(ko.title).toContain("대시보드");
  });

  test("groups recorded-state Unknown causes without recasting them as not applicable", () => {
    const state = (reason: string) => ({
      value: null, source_path: null, observed_at: null, recorded_at: null,
      freshness: "unknown" as const, completeness: null, conflicts: [], reason,
    });
    const snapshot = {
      ...decodeDashboardSnapshot(base),
      resources: [
        {
          id: "mapped", name: "Mapped", type: "compute.container-app", status: "",
          parentId: null, group: null, groupLabel: null, subscription: null,
          subscriptionLabel: null, observedAt: null,
          states: {
            schema_version: "1.0.0" as const,
            operational: state("state_not_recorded"),
            provisioning: state("state_not_recorded"),
            availability: state("state_not_recorded"),
          },
        },
        {
          id: "unclassified", name: "Unclassified", type: "unclassified-resource", status: "",
          parentId: null, group: null, groupLabel: null, subscription: null,
          subscriptionLabel: null, observedAt: null,
          states: {
            schema_version: "1.0.0" as const,
            operational: state("resource_type_unclassified"),
            provisioning: state("resource_type_unclassified"),
            availability: state("resource_type_unclassified"),
          },
        },
      ],
    };
    expect([...dashboardUnknownCounts(snapshot.resources, snapshot)]).toEqual([
      ["stateNotRecorded", 1],
      ["resourceTypeUnclassified", 1],
    ]);
    expect(dashboardResourceState(snapshot.resources[0]!, snapshot, "operation")).toBe("unknown");
  });

  test("separates provider non-exposure and serving evidence from genuine Unknown", () => {
    const state = (value: string | null, reason: string | null, observed_at: string | null = null) => ({
      value,
      source_path: value === null ? null : "state",
      observed_at,
      recorded_at: observed_at,
      freshness: observed_at === null ? "unknown" as const : "fresh" as const,
      completeness: observed_at === null ? null : 1,
      conflicts: [],
      reason,
    });
    const snapshot = {
      ...decodeDashboardSnapshot(base),
      resources: [{
        id: "model", name: "Model", type: "llm-model-deployment", status: "",
        parentId: null, group: null, groupLabel: null, subscription: null,
        subscriptionLabel: null, observedAt: "2026-09-05T03:00:00Z",
        states: {
          schema_version: "1.0.0" as const,
          operational: state(null, "provider_operational_state_not_exposed"),
          provisioning: state("Succeeded", null, "2026-09-05T02:55:00Z"),
          availability: state(null, "provider_availability_state_not_exposed"),
          serving: state("Serving", null, "2026-09-05T03:00:00Z"),
        },
      }],
    };

    expect(dashboardResourceState(snapshot.resources[0]!, snapshot, "operation")).toBe("not-provided");
    expect(dashboardResourceState(snapshot.resources[0]!, snapshot, "resource")).toBe("serving");
    expect(dashboardStateAxis(snapshot.resources[0]!, "resource")).toBe("serving");
    expect(dashboardResourceState(snapshot.resources[0]!, snapshot, "availability")).toBe("not-provided");
    expect(dashboardResourceState(snapshot.resources[0]!, snapshot, "serving")).toBe("serving");
    expect(dashboardResourceState(snapshot.resources[0]!, snapshot, "observation")).toBe("fresh");
    expect(dashboardStateMatchesFilter(snapshot.resources[0]!, snapshot, "operation", "known")).toBe(false);
    expect(dashboardStateMatchesFilter(snapshot.resources[0]!, snapshot, "serving", "serving")).toBe(true);
    expect(dashboardServingRecordedCount(snapshot.resources)).toBe(1);
    expect(dashboardUnknownCounts(snapshot.resources, snapshot).size).toBe(0);
  });

  test("uses semantic colors for qualified success without treating it as health", () => {
    expect(STATE_STYLE.running.tone).toBe("active");
    expect(STATE_STYLE.available.tone).toBe("active");
    expect(STATE_STYLE.completed.tone).toBe("active");
    expect(STATE_STYLE.attached.tone).toBe("active");
    expect(STATE_STYLE.reserved.tone).toBe("active");
    expect(STATE_STYLE.approved.tone).toBe("active");
    expect(STATE_STYLE.connected.tone).toBe("active");
    expect(STATE_STYLE.verified.tone).toBe("active");
    expect(STATE_STYLE.stopped.tone).toBe("negative");
    expect(STATE_STYLE.unavailable.tone).toBe("negative");
    expect(STATE_STYLE.rejected.tone).toBe("negative");
    expect(STATE_STYLE.disconnected.tone).toBe("negative");
    expect(STATE_STYLE.unattached.tone).toBe("attention");
    expect(STATE_STYLE.transitioning.tone).toBe("attention");
    expect(STATE_STYLE.unknown.tone).toBe("attention");
    expect(STATE_STYLE.succeeded.tone).toBe("active");
    expect(STATE_STYLE.recorded.tone).toBe("neutral");
  });

  test("maps disk, link, endpoint, and run-command operational states to semantic tones", () => {
    const fact = (value: string | null, reason: string | null = null) => ({
      value,
      source_path: value === null ? null : "state",
      observed_at: value === null ? null : "2026-09-05T03:00:00Z",
      recorded_at: value === null ? null : "2026-09-05T03:00:00Z",
      freshness: value === null ? "unknown" as const : "fresh" as const,
      completeness: value === null ? null : 1,
      conflicts: [],
      reason,
    });
    const snapshot = decodeDashboardSnapshot(base);
    const withOp = (value: string) => ({
      ...snapshot.resources[0]!,
      states: {
        schema_version: "1.0.0" as const,
        operational: fact(value),
        provisioning: fact("Succeeded"),
        availability: fact(null, "provider_availability_state_not_exposed"),
      },
    });

    expect(dashboardResourceState(withOp("Completed"), snapshot, "resource")).toBe("completed");
    expect(dashboardResourceState(withOp("Attached"), snapshot, "resource")).toBe("attached");
    expect(dashboardResourceState(withOp("Reserved"), snapshot, "resource")).toBe("reserved");
    expect(dashboardResourceState(withOp("Unattached"), snapshot, "resource")).toBe("unattached");
    expect(dashboardResourceState(withOp("Approved"), snapshot, "resource")).toBe("approved");
    expect(dashboardResourceState(withOp("Disconnected"), snapshot, "resource")).toBe("disconnected");
    expect(dashboardResourceState(withOp("Verified"), snapshot, "resource")).toBe("verified");
    expect(dashboardResourceState(withOp("Pending"), snapshot, "resource")).toBe("transitioning");
    expect(dashboardResourceState(withOp("TimedOut"), snapshot, "resource")).toBe("failed");
    expect(dashboardFallbackPresentation(withOp("Completed"), snapshot, "availability")).toEqual({
      state: "completed",
      tone: "active",
      axis: "operational",
    });
  });

  test("falls back to concrete provisioning when availability is Unknown", () => {
    const snapshot = decodeDashboardSnapshot(base);
    const resource = {
      ...snapshot.resources[0]!,
      states: {
        schema_version: "1.0.0" as const,
        operational: {
          value: null, source_path: null, observed_at: null, recorded_at: null,
          freshness: "unknown" as const, completeness: null, conflicts: [],
          reason: "state_not_applicable",
        },
        provisioning: {
          value: "Succeeded", source_path: "provisioningState",
          observed_at: "2026-09-05T03:00:00Z", recorded_at: "2026-09-05T03:00:00Z",
          freshness: "fresh" as const, completeness: 1, conflicts: [], reason: null,
        },
        availability: {
          value: "Unknown", source_path: "availabilityState",
          observed_at: "2026-09-05T03:00:00Z", recorded_at: "2026-09-05T03:00:00Z",
          freshness: "fresh" as const, completeness: 1, conflicts: [], reason: null,
        },
      },
    };

    expect(dashboardStateAxis(resource, "resource")).toBe("provisioning");
    expect(dashboardResourceState(resource, snapshot, "resource")).toBe("succeeded");
    expect(dashboardResourceState(resource, snapshot, "availability")).toBe("unknown");
  });

  test("uses qualified provisioning success as a positive representative fallback", () => {
    const state = (value: string | null, reason: string | null) => ({
      value,
      source_path: value === null ? null : "provisioningState",
      observed_at: value === null ? null : "2026-09-05T03:00:00Z",
      recorded_at: value === null ? null : "2026-09-05T03:00:00Z",
      freshness: value === null ? "unknown" as const : "fresh" as const,
      completeness: value === null ? null : 1,
      conflicts: [],
      reason,
    });
    const snapshot = decodeDashboardSnapshot(base);
    const resource = {
      ...snapshot.resources[0]!,
      states: {
        schema_version: "1.0.0" as const,
        operational: state(null, "provider_operational_state_not_exposed"),
        provisioning: state("Succeeded", null),
        availability: state(null, "provider_availability_state_not_exposed"),
      },
    };

    expect(dashboardStateAxis(resource, "resource")).toBe("provisioning");
    expect(dashboardResourceState(resource, snapshot, "resource")).toBe("succeeded");
    expect(STATE_STYLE[dashboardResourceState(resource, snapshot, "resource")].tone).toBe("active");
  });

  test("shows a generation-recorded managed identity as observed without inventing health", () => {
    const missing = (reason: string) => ({
      value: null, source_path: null, observed_at: null, recorded_at: null,
      freshness: "unknown" as const, completeness: null, conflicts: [], reason,
    });
    const snapshot = {
      ...decodeDashboardSnapshot(base),
      source: "inventory_snapshot_resource",
      recordedStates: true,
    };
    const resource = {
      ...snapshot.resources[0]!,
      type: "managed-identity",
      observedAt: null,
      states: {
        schema_version: "1.0.0" as const,
        operational: missing("state_not_applicable"),
        provisioning: missing("state_not_recorded"),
        availability: missing("provider_availability_state_not_exposed"),
      },
    };

    expect(dashboardResourceState(resource, snapshot, "resource")).toBe("observed");
    expect(STATE_STYLE[dashboardResourceState(resource, snapshot, "resource")].tone).toBe("active");
    expect(dashboardStateAxis(resource, "resource")).toBeNull();
    expect(dashboardResourceState(resource, snapshot, "operation")).toBe("not-applicable");
    expect(dashboardResourceState(resource, snapshot, "availability")).toBe("not-provided");
    expect(dashboardResourceState(resource, { ...snapshot, freshness: "stale" }, "resource")).toBe("unknown");
    for (const patch of [
      { recordedStates: false },
      { source: "other-source" },
      { truncated: true },
      { limitations: ["source_incomplete"] },
    ]) {
      expect(dashboardResourceState(resource, { ...snapshot, ...patch }, "resource")).toBe("unknown");
    }
  });

  test("prefers a recorded provisioning value over a no-traffic serving reason", () => {
    const state = (value: string | null, reason: string | null) => ({
      value,
      source_path: value === null ? null : "state",
      observed_at: value === null ? null : "2026-09-05T03:00:00Z",
      recorded_at: value === null ? null : "2026-09-05T03:00:00Z",
      freshness: value === null ? "unknown" as const : "fresh" as const,
      completeness: value === null ? null : 1,
      conflicts: [],
      reason,
    });
    const snapshot = decodeDashboardSnapshot(base);
    const resource = {
      ...snapshot.resources[0]!,
      states: {
        schema_version: "1.0.0" as const,
        operational: state(null, "provider_operational_state_not_exposed"),
        provisioning: state("Succeeded", null),
        availability: state(null, "provider_availability_state_not_exposed"),
        serving: state(null, "model_serving_not_observed"),
      },
    };

    expect(dashboardStateAxis(resource, "resource")).toBe("provisioning");
    expect(dashboardResourceState(resource, snapshot, "resource")).toBe("succeeded");
  });

  test("renders an explicit provider Unknown value as neutral recorded evidence", () => {
    const snapshot = decodeDashboardSnapshot(base);
    const resource = {
      ...snapshot.resources[0]!,
      states: {
        schema_version: "1.0.0" as const,
        operational: {
          value: null, source_path: null, observed_at: null, recorded_at: null,
          freshness: "unknown" as const, completeness: null, conflicts: [],
          reason: "state_not_applicable",
        },
        provisioning: {
          value: null, source_path: null, observed_at: null, recorded_at: null,
          freshness: "unknown" as const, completeness: null, conflicts: [],
          reason: "state_not_recorded",
        },
        availability: {
          value: "Unknown", source_path: "availabilityState",
          observed_at: "2026-09-05T03:00:00Z", recorded_at: "2026-09-05T03:00:00Z",
          freshness: "fresh" as const, completeness: 1, conflicts: [], reason: null,
        },
      },
    };

    expect(dashboardStateAxis(resource, "resource")).toBe("availability");
    expect(dashboardResourceState(resource, snapshot, "resource")).toBe("recorded");
    expect(dashboardResourceState(resource, snapshot, "availability")).toBe("unknown");
  });

  test("stale serving evidence is visible but not counted as currently serving", () => {
    const snapshot = {
      ...decodeDashboardSnapshot(base),
      resources: [{
        id: "model", name: "Model", type: "llm-model-deployment", status: "",
        parentId: null, group: null, groupLabel: null, subscription: null,
        subscriptionLabel: null, observedAt: "2026-09-05T02:00:00Z",
        states: {
          schema_version: "1.0.0" as const,
          operational: {
            value: null, source_path: null, observed_at: null, recorded_at: null,
            freshness: "unknown" as const, completeness: null, conflicts: [],
            reason: "provider_operational_state_not_exposed",
          },
          provisioning: {
            value: "Succeeded", source_path: "provisioningState",
            observed_at: "2026-09-05T02:00:00Z", recorded_at: "2026-09-05T02:00:00Z",
            freshness: "stale" as const, completeness: 1, conflicts: [], reason: "state_stale",
          },
          availability: {
            value: null, source_path: null, observed_at: null, recorded_at: null,
            freshness: "unknown" as const, completeness: null, conflicts: [],
            reason: "provider_availability_state_not_exposed",
          },
          serving: {
            value: "Serving", source_path: "servingState",
            observed_at: "2026-09-05T02:00:00Z", recorded_at: "2026-09-05T02:00:00Z",
            freshness: "stale" as const, completeness: 1, conflicts: [], reason: "state_stale",
          },
        },
      }],
    };

    expect(dashboardResourceState(snapshot.resources[0]!, snapshot, "serving")).toBe("stale");
    expect(dashboardStateMatchesFilter(snapshot.resources[0]!, snapshot, "serving", "known")).toBe(false);
    expect(dashboardServingRecordedCount(snapshot.resources)).toBe(0);
  });
});
