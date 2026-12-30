// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { afterEach, expect, test, vi } from "vitest";

afterEach(() => {
  vi.unstubAllGlobals();
});

test("rejects v1 frames with mismatched request ids or missing sequences", async () => {
  for (const [variant, expectedSource] of [
    ["mismatch", "unavailable (stream request mismatch)"],
    ["missing-sequence", "unavailable (missing stream sequence)"],
  ] as const) {
    vi.resetModules();
    vi.stubGlobal(
      "fetch",
      vi.fn(async (_input, init) => {
        const request = JSON.parse(String(init?.body)) as { request_id: string };
        const payload = {
          v: 1,
          request_id: variant === "mismatch" ? "another-request" : request.request_id,
          ...(variant === "mismatch" ? { seq: 1 } : {}),
          answer: "must not be accepted",
          model: "gpt-test",
        };
        const validToken = {
          v: 1,
          request_id: request.request_id,
          seq: 1,
          revision: 0,
          delta: "must be discarded",
        };
        return new Response(
          `event: token\ndata: ${JSON.stringify(validToken)}\n\n` +
            `event: done\ndata: ${JSON.stringify(payload)}\n\n`,
        );
      }),
    );
    const backend = await import("./backend");
    backend.fallbackTypewriter.intervalMs = 0;
    const tokens: string[] = [];

    const reply = await backend.askBackendStream("q", null, [], {
      onToken: (token) => tokens.push(token),
    });

    expect(reply.source).toBe(expectedSource);
    expect(reply.text).toBe(
      "FDAI rejected an inconsistent conversation response. No answer was accepted.",
    );
    expect(tokens.join("")).toBe(reply.text);
    expect(tokens.join("")).not.toContain("must be discarded");
    expect(reply.verification).toBeUndefined();
  }
});

test("accepts an evidence-bound ontology query done frame", async () => {
  const digest = `sha256:${"a".repeat(64)}`;
  let submittedRequestId = "";
  vi.stubGlobal(
    "fetch",
    vi.fn(async (_input, init) => {
      const request = JSON.parse(String(init?.body)) as { request_id: string };
      submittedRequestId = request.request_id;
      return new Response(
        `event: done\ndata: ${JSON.stringify({
        seq: 1,
        revision: 0,
        status: "answered",
        answer: "Verified ontology query completed.",
        source: "ontology-query",
        assessment_id: `conversation-assessment:${"b".repeat(64)}`,
        semantic_receipt: {
          schema_version: "1.0.0",
          projection_id: `00000000-0000-4000-8000-${"0".repeat(12)}`,
          request_id: request.request_id,
          disposition: "answered",
          reason_code: "verified_answer",
          semantic_route: "verified_query_plan",
          ontology_release_digest: digest,
          principal_manifest_digest: digest,
          plan_digest: digest,
          execution_receipt_digest: digest,
          execution_authority: false,
        },
        verification: {
          status: "verified",
          authority: "ontology-query",
          checks_completed: 1,
          checks_total: 1,
          evidence_refs: ["inventory:evidence-1"],
          reason_code: "semantic_answer_verified",
          claims: [],
          failed_claim_ids: [],
        },
        intent_graph: {
          schema_version: 2,
          goals: [{
            goal_id: "goal-1",
            intent: "object_set",
            capability: "query.object_set",
            arguments: {},
            depends_on: [],
            evidence_mode: "operational",
            freshness_required: true,
            confidence: 1,
            alternatives: [],
          }],
          clarification: null,
          confidence: 1,
          action_posture: "advise_only",
        },
        intent_graph_evidence: {
          schema_version: 2,
          status: "completed",
          evidence_mode: "operational_grounded",
          goals: [{
            task_id: "query:resources",
            goal_id: "goal-1",
            intent: "object_set",
            capability: "query.object_set",
            evidence_mode: "operational",
            status: "completed",
            duration_ms: 5,
            depends_on: [],
            started_at: "2026-08-11T00:00:00Z",
            completed_at: "2026-08-11T00:00:00Z",
            evidence_refs: ["inventory:evidence-1"],
          }],
        },
        })}\n\n`,
      );
    }),
  );
  const backend = await import("./backend");

  const reply = await backend.askBackendStream("show resources", null, [], {
    onToken: () => undefined,
  });

  expect(reply.text).toBe("Verified ontology query completed.");
  expect(reply.source).toBe("ontology-query");
  expect(reply.assessmentId).toBe(`conversation-assessment:${"b".repeat(64)}`);
  expect(reply.verification?.status).toBe("verified");
  expect(reply.verification?.evidence_refs).toEqual(["inventory:evidence-1"]);
  expect(reply.intentGraphEvidence?.evidence_mode).toBe("operational_grounded");
  expect(reply.semanticReceipt).toMatchObject({
    projection_id: `00000000-0000-4000-8000-${"0".repeat(12)}`,
    request_id: submittedRequestId,
    ontology_release_digest: digest,
    principal_manifest_digest: digest,
    plan_digest: digest,
    execution_receipt_digest: digest,
    execution_authority: false,
  });
});

test("preserves an Operator runtime hold receipt", async () => {
  let submittedRequestId = "";
  vi.stubGlobal(
    "fetch",
    vi.fn(async (_input, init) => {
      const request = JSON.parse(String(init?.body)) as { request_id: string };
      submittedRequestId = request.request_id;
      return new Response(
        `event: done\ndata: ${JSON.stringify({
          seq: 1,
          revision: 0,
          status: "held",
          answer: "The request was held because verified semantic transport is unavailable. (semantic_transport_unavailable)",
          source: "semantic-runtime",
          semantic_receipt: {
            schema_version: "1.0.0",
            projection_id: request.request_id,
            request_id: request.request_id,
            disposition: "held",
            reason_code: "semantic_transport_unavailable",
            unavailable_reason: "semantic_planner_unavailable",
            execution_authority: false,
          },
        })}\n\n`,
      );
    }),
  );
  const backend = await import("./backend");

  const reply = await backend.askBackendStream("show resources", null, [], {
    onToken: () => undefined,
  });

  expect(reply.source).toBe("semantic-runtime");
  expect(reply.semanticReceipt).toEqual({
    schema_version: "1.0.0",
    projection_id: submittedRequestId,
    request_id: submittedRequestId,
    disposition: "held",
    reason_code: "semantic_transport_unavailable",
    unavailable_reason: "semantic_planner_unavailable",
    execution_authority: false,
  });
});
