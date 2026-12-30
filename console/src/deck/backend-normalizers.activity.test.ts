// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import {
  parseConfirmedAnswerSegment,
  parseEvidenceBranch,
  parseInvestigationActivity,
  parseInvestigationMilestone,
  parseResourceContext,
  parseRetrievalSourcePreviews,
} from "./backend-normalizers";

function activity(execution: Record<string, unknown>) {
  return {
    activity_id: "metrics",
    kind: "metrics.querying",
    status: "completed",
    label: "Query metrics",
    agent: "Heimdall",
    completed: 1,
    total: 1,
    execution,
  };
}

describe("parseInvestigationActivity model calls", () => {
  const base = {
    activity_id: "semantic:model:1",
    kind: "model_call",
    status: "running",
    label: "개념 선택 모델 호출",
    completed: null,
    total: null,
  };

  it("keeps the closed stage, model, and duration so the Console can localize the row", () => {
    expect(parseInvestigationActivity({
      ...base,
      model_call: { stage: "concept_chooser", model: "narrator-mini", duration_ms: 2300 },
    })?.modelCall).toEqual({ stage: "concept_chooser", model: "narrator-mini", durationMs: 2300 });
  });

  it("drops an unknown stage and falls back to the server label", () => {
    const parsed = parseInvestigationActivity({ ...base, model_call: { stage: "free text" } });

    expect(parsed?.modelCall).toBeUndefined();
    expect(parsed?.label).toBe("개념 선택 모델 호출");
  });
});

describe("parseResourceContext", () => {
  it("accepts only bounded server-backed context", () => {
    expect(parseResourceContext({
      name: "db-current",
      resource_type: "postgresql-server",
      evidence_ref: "inventory:/subscriptions/test/resourceGroups/rg/providers/db/current",
    })).toEqual({
      name: "db-current",
      resource_type: "postgresql-server",
      evidence_ref: "inventory:/subscriptions/test/resourceGroups/rg/providers/db/current",
    });
    expect(parseResourceContext({
      name: "vm-latest",
      resource_type: "microsoft.compute.virtualmachines",
      evidence_ref: "subscription-health:azure-resource-graph@2026-08-01T02:00:00Z",
      resource_group: "rg-example",
      event_at: "2026-08-01T01:34:20Z",
      event_status: "Unavailable",
    })).toEqual({
      name: "vm-latest",
      resource_type: "microsoft.compute.virtualmachines",
      evidence_ref: "subscription-health:azure-resource-graph@2026-08-01T02:00:00Z",
      resource_group: "rg-example",
      event_at: "2026-08-01T01:34:20Z",
      event_status: "Unavailable",
    });
    expect(parseResourceContext({
      name: "vm-latest",
      resource_type: "microsoft.compute.virtualmachines",
      evidence_ref: "subscription-health:azure-resource-graph@2026-08-01T02:00:00Z",
      event_at: "not-a-time",
    })).toBeUndefined();
    expect(parseResourceContext({
      name: "db-current",
      resource_type: "postgresql-server",
      evidence_ref: "client-asserted:/subscriptions/test",
    })).toBeUndefined();
  });
});

describe("parseInvestigationActivity execution evidence", () => {
  it("accepts server query evidence without presenting it as a shell command", () => {
    const parsed = parseInvestigationActivity(activity({
      tool: "FDAI inventory",
      command: '{"query":{"source":"current"}}',
      input_kind: "query",
      redacted: true,
    }));

    expect(parsed?.execution).toMatchObject({
      tool: "FDAI inventory",
      inputKind: "query",
    });
  });

  it("preserves strict internal query provenance", () => {
    const parsed = parseInvestigationActivity(activity({
      tool: "Ontology query",
      command: '{"capability":"query.object_set"}',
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
    }));

    expect(parsed?.execution?.target).toEqual({
      interfaceKind: "internal_query",
      service: "core-control-plane",
      component: "OntologyQueryPlanExecutor",
      operation: "object_set_materialization",
      sourceKind: "ontology_instance_store",
      transport: "event_bus",
    });
  });

  it("rejects malformed or contradictory execution provenance", () => {
    expect(parseInvestigationActivity(activity({
      tool: "Ontology query",
      command: "query",
      input_kind: "query",
      target: {
        interface_kind: "http",
        service: "core-control-plane",
        component: "OntologyQueryPlanExecutor",
        operation: "object_set_materialization",
      },
      redacted: true,
    }))?.execution).toBeUndefined();
    expect(parseInvestigationActivity(activity({
      tool: "Ontology query",
      command: "query",
      input_kind: "query",
      target: {
        interface_kind: "internal_query",
        service: "core-control-plane",
        component: "OntologyQueryPlanExecutor",
        operation: "object_set_materialization",
        endpoint: { method: "GET", path: "/ontology/graph" },
      },
      redacted: true,
    }))?.execution).toBeUndefined();
  });

  it("rejects unknown execution input kinds", () => {
    const parsed = parseInvestigationActivity(activity({
      tool: "FDAI inventory",
      command: "query",
      input_kind: "script",
      redacted: true,
    }));

    expect(parsed?.execution).toBeUndefined();
  });

  it("accepts bounded evidence attested as redacted", () => {
    const parsed = parseInvestigationActivity(activity({
      tool: "Azure CLI",
      command: "az monitor metrics list --resource <resource-id>",
      input_kind: "command",
      redacted: true,
      output: "{\"value\": []}",
      output_truncated: true,
      exit_code: 0,
      started_at: "2026-07-24T05:00:00Z",
      completed_at: "2026-07-24T05:00:04Z",
      duration_ms: 4000,
    }));

    expect(parsed?.execution).toEqual({
      tool: "Azure CLI",
      command: "az monitor metrics list --resource <resource-id>",
      inputKind: "command",
      redacted: true,
      output: "{\"value\": []}",
      outputTruncated: true,
      exitCode: 0,
      startedAt: "2026-07-24T05:00:00Z",
      completedAt: "2026-07-24T05:00:04Z",
      durationMs: 4000,
    });
    expect(parsed?.agent).toBe("Heimdall");
  });

  it("drops execution evidence without a redaction attestation", () => {
    const parsed = parseInvestigationActivity(activity({
      tool: "Azure CLI",
      command: "az account show",
      redacted: false,
    }));

    expect(parsed?.execution).toBeUndefined();
  });

  it("rejects oversized or contradictory activity metadata", () => {
    expect(parseInvestigationActivity({
      ...activity({}),
      label: "x".repeat(513),
    })).toBeNull();
    expect(parseInvestigationActivity({
      ...activity({}),
      completed: 2,
      total: 1,
    })).toBeNull();
  });
});

describe("bounded investigation presentation metadata", () => {
  it("rejects oversized milestones", () => {
    expect(parseInvestigationMilestone({
      message_id: "milestone",
      text: "x".repeat(16 * 1024 + 1),
    })).toBeNull();
  });

  it("drops an oversized milestone agent identity", () => {
    expect(parseInvestigationMilestone({
      message_id: "milestone",
      text: "done",
      agent: "A".repeat(65),
    })).toEqual({ messageId: "milestone", text: "done" });
  });

  it("drops oversized retrieval previews", () => {
    expect(parseRetrievalSourcePreviews([{
      kind: "source",
      label: "x".repeat(513),
      detail: "detail",
      side_effect_class: "read",
    }])).toEqual([]);
  });
});

describe("progressive branch and confirmed segment boundaries", () => {
  it("accepts a bounded terminal branch and confirmed replacement", () => {
    expect(parseEvidenceBranch({
      branch_id: "request-1:tool",
      branch_kind: "tool",
      parent_branch_id: null,
      status: "completed",
      summary: "tool evidence ready",
      started_at: "2026-07-27T01:00:00Z",
      completed_at: "2026-07-27T01:00:01Z",
      duration_ms: 1000,
      evidence_refs: ["tool:result:1"],
    })).toEqual(expect.objectContaining({
      branchId: "request-1:tool",
      status: "completed",
      evidenceRefs: ["tool:result:1"],
    }));
    expect(parseConfirmedAnswerSegment({
      segment_index: 0,
      text: "Verified answer",
      status: "corrected",
      evidence_refs: ["tool:result:1"],
      replace_start: 0,
      replace_end: 5,
    }, 1)).toEqual(expect.objectContaining({
      text: "Verified answer",
      revision: 1,
      status: "corrected",
    }));
  });

  it("rejects premature evidence, reversed time, and unverified confirmation", () => {
    const running = {
      branch_id: "request-1:tool",
      branch_kind: "tool",
      parent_branch_id: null,
      status: "running",
      summary: "checking",
      started_at: "2026-07-27T01:00:01Z",
      evidence_refs: ["premature"],
    };
    expect(parseEvidenceBranch(running)).toBeNull();
    expect(parseEvidenceBranch({
      ...running,
      status: "completed",
      completed_at: "2026-07-27T01:00:00Z",
      evidence_refs: [],
    })).toBeNull();
    expect(parseConfirmedAnswerSegment({
      segment_index: 0,
      text: "Draft",
      status: "unverified",
      evidence_refs: [],
    }, 0)).toBeNull();
  });
});
