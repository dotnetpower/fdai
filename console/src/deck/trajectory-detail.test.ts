// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";

import { parseTrajectoryDetail } from "./trajectory-detail";

function detail() {
  return {
    schema_version: 1,
    activities: [{
      activity_id: "query-1",
      kind: "query",
      status: "completed",
      label: "Query inventory",
      completed: 1,
      total: 1,
      execution: {
        tool: "inventory",
        command: '{"query":"status"}',
        input_kind: "query",
        target: {
          interface_kind: "internal_query",
          service: "core-control-plane",
          component: "OntologyQueryPlanExecutor",
          operation: "object_set_materialization",
          source_kind: "ontology_instance_store",
          transport: "event_bus",
        },
        redacted: true,
        output: '{"count":2}',
        output_truncated: false,
      },
    }],
    branches: [{
      branch_id: "branch-1",
      branch_kind: "operational",
      parent_branch_id: null,
      status: "completed",
      summary: "Evidence ready",
      started_at: "2026-07-31T01:00:00Z",
      completed_at: "2026-07-31T01:00:01Z",
      duration_ms: 1000,
      evidence_refs: ["evidence:1"],
    }],
    milestones: [{
      message_id: "milestone-1",
      text: "Inventory complete",
      agent: "Bragi",
      recorded_at: "2026-07-31T01:00:01Z",
    }],
    omitted: { activities: 0, branches: 0, milestones: 0 },
    truncated_outputs: 0,
  };
}

describe("parseTrajectoryDetail", () => {
  it("accepts bounded wire detail and preserves execution evidence", () => {
    const parsed = parseTrajectoryDetail(detail());

    expect(parsed?.activities[0]?.execution?.output).toBe('{"count":2}');
    expect(parsed?.activities[0]?.execution?.target?.interfaceKind).toBe("internal_query");
    expect(parsed?.branches[0]?.status).toBe("completed");
    expect(parsed?.milestones[0]?.recordedAt).toBe("2026-07-31T01:00:01Z");
  });

  it("accepts the normalized browser-local shape", () => {
    const parsed = parseTrajectoryDetail(detail());

    expect(parseTrajectoryDetail(parsed)).toEqual(parsed);
  });

  it("keeps valid work progress contracts and drops only a malformed one", () => {
    const parsed = parseTrajectoryDetail({
      ...detail(),
      work_progress_shape: { schema_version: 1, density: "procedural", waves: 2, planned_reads: 4 },
      turn_budget: { schema_version: 1, complete: true, as_of: "2026-07-31T01:00:02Z",
        model_calls: { used: 9, reserved: 0, maximum: 5 },
        tokens: { used: 1, reserved: 0, maximum: 10 },
        elapsed_ms: { used: 1, reserved: 0, maximum: 10 } },
      context_receipts: [{ receipt_id: "ctx-1", kind: "operator_preference", digest: "b".repeat(64),
        observed_at: "2026-07-31T01:00:00Z", freshness: "stale", label: "Short answers" }],
    });

    expect(parsed?.activities).toHaveLength(1);
    expect(parsed?.work_progress_shape?.density).toBe("procedural");
    expect(parsed?.turn_budget).toBeUndefined();
    expect(parsed?.context_receipts?.[0]?.freshness).toBe("stale");
    expect(parseTrajectoryDetail(parsed)).toEqual(parsed);
  });

  it.each([
    { schema_version: 2 },
    { activities: Array(9).fill(detail().activities[0]) },
    { branches: [detail().branches[0], detail().branches[0]] },
    { omitted: { activities: -1, branches: 0, milestones: 0 } },
    { milestones: [{ ...detail().milestones[0], recorded_at: "invalid" }] },
    { activities: [{ ...detail().activities[0], execution: {
      ...detail().activities[0]!.execution,
      redacted: false,
    } }] },
  ])("rejects malformed, oversized, or duplicate detail", (override) => {
    expect(parseTrajectoryDetail({ ...detail(), ...override })).toBeUndefined();
  });
});
