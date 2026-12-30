// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/**
 * Unavailable-result typewriter test for :func:`askBackendStream`.
 *
 * When the SSE endpoint fails (offline, 501, error frame, ...) the deck
 * types an explicit unavailable result through ``onToken``. It never sends
 * the operator's words through the retired local lexical answerer.
 *
 * Read-only, hermetic: mocked fetch, patched typewriter cadence to 0ms.
 */
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import type { ViewSnapshot } from "./context";

function snap(): ViewSnapshot {
  return {
    routeId: "live",
    routeLabel: "Live cockpit",
    headline: "60 tiles",
    capturedAt: "2026-07-12T00:00:00+00:00",
    facts: [],
    records: {},
  };
}

function verifiedEvidence(evidenceRefs: readonly string[] = []) {
  return {
    status: "verified",
    authority: "ontology-query",
    checks_completed: 1,
    checks_total: 1,
    evidence_refs: evidenceRefs,
    reason_code: "semantic_answer_verified",
  };
}

function ontologySnap(): ViewSnapshot {
  return {
    routeId: "ontology",
    routeLabel: "Ontology",
    purpose: "Browse ObjectTypes, LinkTypes, and ActionTypes registered on this deployment.",
    headline: "28 ObjectTypes - 45 LinkTypes - 40 ActionTypes",
    capturedAt: "2026-07-21T00:00:00Z",
    facts: [
      { key: "selected_object_type", value: "Agent" },
      { key: "object_type_count", value: 28 },
      { key: "link_type_count", value: 45 },
      { key: "action_type_count", value: 40 },
    ],
    records: {
      object_types: [{ name: "Agent" }, { name: "Issue" }],
      relationships: [{ link: "owns", from: "Agent", to: "Resource" }],
      action_types: [{ name: "restart-service" }],
    },
  };
}

describe("askBackendStream fallback typewriter", () => {
  beforeEach(() => {
    vi.resetModules();
  });
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  test("offline unavailable result types without interpreting the prompt", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async () => {
        throw new TypeError("network offline");
      }),
    );
    const mod = await import("./backend");
    // Patch to 0ms so the test finishes instantly but the chunking loop
    // still runs and fires onToken per chunk.
    mod.fallbackTypewriter.intervalMs = 0;

    const deltas: string[] = [];
    const reply = await mod.askBackendStream("what is FDAI", snap(), [], {
      onToken: (d) => deltas.push(d),
    });

    expect(reply.text.length).toBeGreaterThan(0);
    // If the unavailable result arrived at once we'd see length === 1;
    // the typewriter must produce many chunks.
    expect(deltas.length).toBeGreaterThan(2);
    // And the accumulated deltas MUST reconstruct the final reply text exactly.
    expect(deltas.join("")).toBe(reply.text);
    expect(reply.source).toBe("unavailable (offline)");
    expect(reply.text).toBe(
      "FDAI could not reach the conversation service. No answer was produced.",
    );
    expect(reply.citations).toEqual([]);
  });

  test("501 unavailable result also types in progressively", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(
        async () =>
          new Response(JSON.stringify({ error: "off" }), {
            status: 501,
            headers: { "content-type": "application/json" },
          }),
      ),
    );
    const mod = await import("./backend");
    mod.fallbackTypewriter.intervalMs = 0;

    const deltas: string[] = [];
    const reply = await mod.askBackendStream("hi", snap(), [], {
      onToken: (d) => deltas.push(d),
    });

    expect(deltas.length).toBeGreaterThan(2);
    expect(deltas.join("")).toBe(reply.text);
    expect(reply.source).toBe("unavailable (model not configured)");
  });

  test("background-tab fallback completes without timer throttling", async () => {
    vi.stubGlobal("document", { visibilityState: "hidden" });
    vi.stubGlobal(
      "fetch",
      vi.fn(async () => {
        throw new TypeError("network offline");
      }),
    );
    const mod = await import("./backend");
    mod.fallbackTypewriter.intervalMs = 10_000;

    const deltas: string[] = [];
    const reply = await mod.askBackendStream("what is FDAI", snap(), [], {
      onToken: (delta) => deltas.push(delta),
    });

    expect(deltas.join("")).toBe(reply.text);
    expect(reply.source).toBe("unavailable (offline)");
  });

  test("unfocused-window fallback also skips cosmetic pacing", async () => {
    vi.stubGlobal("document", { visibilityState: "visible", hasFocus: () => false });
    vi.stubGlobal(
      "fetch",
      vi.fn(async () => {
        throw new TypeError("network offline");
      }),
    );
    const mod = await import("./backend");
    mod.fallbackTypewriter.intervalMs = 10_000;

    const deltas: string[] = [];
    const reply = await mod.askBackendStream("what is FDAI", snap(), [], {
      onToken: (delta) => deltas.push(delta),
    });

    expect(deltas.join("")).toBe(reply.text);
  });

  test("abort during fallback stops emitting further chunks", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async () => {
        throw new TypeError("network offline");
      }),
    );
    const mod = await import("./backend");
    // Use a real (non-zero) cadence so we can abort mid-stream.
    mod.fallbackTypewriter.intervalMs = 10;

    const controller = new AbortController();
    const deltas: string[] = [];
    const p = mod.askBackendStream("what is FDAI", snap(), [], {
      onToken: (d) => {
        deltas.push(d);
        // Abort right after the first chunk lands.
        if (deltas.length === 1) controller.abort();
      },
      signal: controller.signal,
    });
    const reply = await p;

    // Aborting after 1 chunk means the typewriter loop bails out and NO
    // further chunks arrive - the deck keeps whatever streamed so far.
    expect(deltas.length).toBe(1);
    expect(reply.text).toBe(deltas.join(""));
    expect(reply.source).toBe("stopped");
  });

  test("SSE burst arrival is paced by the client-side typewriter", async () => {
    // Reasoning-family models spend N seconds thinking then flush the whole
    // answer as one TCP write. The client pacer MUST fan those tokens out
    // over time so the deck looks streaming even when all deltas land in
    // the same event-loop tick.
    const bigAnswer = "hello world foo bar baz qux quux corge grault garply";
    const sseBody = [
      `event: token\ndata: {"delta": "${bigAnswer}"}\n\n`,
      `event: done\ndata: {"answer": "${bigAnswer}", "model": "gpt-test", "latency_ms": 1500}\n\n`,
    ].join("");
    // ReadableStream feeds the whole body in ONE chunk to simulate a burst.
    const stream = new ReadableStream<Uint8Array>({
      start(controller) {
        controller.enqueue(new TextEncoder().encode(sseBody));
        controller.close();
      },
    });
    vi.stubGlobal(
      "fetch",
      vi.fn(
        async () =>
          new Response(stream, {
            status: 200,
            headers: { "content-type": "text/event-stream" },
          }),
      ),
    );
    const mod = await import("./backend");
    mod.streamBurstPacer.intervalMs = 5;

    const stamps: number[] = [];
    const t0 = Date.now();
    const reply = await mod.askBackendStream("q", snap(), [], {
      onToken: () => stamps.push(Date.now() - t0),
    });

    expect(reply.text).toBe(bigAnswer);
    // The pacer must have produced multiple paints, not one atomic drop.
    expect(stamps.length).toBeGreaterThan(2);
    expect(stamps.length).toBeGreaterThanOrEqual(5);
    // Total pacing span > 0 (paints spread over time, not all at t=0).
    const span = stamps[stamps.length - 1]! - stamps[0]!;
    expect(span).toBeGreaterThan(0);
  });

  test("typed evidence hold rejects streamed text without a canonical terminal answer", async () => {
    const done = {
      verification: {
        status: "unverified",
        authority: "ontology-query",
        checks_completed: 1,
        checks_total: 2,
        evidence_refs: ["evidence-1"],
        reason_code: "semantic_evidence_held",
      },
      semantic_receipt: {
        schema_version: "1.0.0",
        projection_id: "00000000-0000-0000-0000-000000000000",
        request_id: "00000000-0000-0000-0000-000000000000",
        disposition: "held",
        reason_code: "semantic_evidence_held",
        unavailable_reason: "authoritative_evidence_unavailable",
        plan_digest: `sha256:${"a".repeat(64)}`,
        execution_receipt_digest: `sha256:${"b".repeat(64)}`,
        execution_authority: false,
      },
    };
    vi.stubGlobal(
      "fetch",
      vi.fn(
        async (_input, init) => {
          const request = JSON.parse(String(init?.body)) as { request_id: string };
          done.semantic_receipt.request_id = request.request_id;
          const sseBody = [
            'event: token\ndata: {"delta":"unverified streamed draft"}\n\n',
            `event: done\ndata: ${JSON.stringify(done)}\n\n`,
          ].join("");
          return new Response(sseBody, {
            status: 200,
            headers: { "content-type": "text/event-stream" },
          });
        },
      ),
    );
    const mod = await import("./backend");
    mod.fallbackTypewriter.intervalMs = 0;
    const revisions: Array<{ answer: string; revision: number }> = [];

    const reply = await mod.askBackendStream("q", snap(), [], {
      onToken: () => {},
      onRevision: (answer, revision) => revisions.push({ answer, revision }),
    });

    expect(reply.source).toBe("unavailable (typed evidence hold missing canonical answer)");
    expect(reply.text).not.toContain("unverified streamed draft");
    expect(revisions).toContainEqual({ answer: "", revision: 1 });
  });

  test("typed evidence hold rejects a whitespace-only canonical answer", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async (_input, init) => {
        const request = JSON.parse(String(init?.body)) as { request_id: string };
        const done = {
          answer: "   ",
          verification: {
            status: "unverified",
            authority: "ontology-query",
            checks_completed: 1,
            checks_total: 2,
            evidence_refs: ["evidence-1"],
            reason_code: "semantic_evidence_held",
          },
          semantic_receipt: {
            schema_version: "1.0.0",
            projection_id: "00000000-0000-0000-0000-000000000000",
            request_id: request.request_id,
            disposition: "held",
            reason_code: "semantic_evidence_held",
            unavailable_reason: "authoritative_evidence_unavailable",
            plan_digest: `sha256:${"a".repeat(64)}`,
            execution_receipt_digest: `sha256:${"b".repeat(64)}`,
            execution_authority: false,
          },
        };
        return new Response(`event: done\ndata: ${JSON.stringify(done)}\n\n`);
      }),
    );
    const mod = await import("./backend");
    mod.fallbackTypewriter.intervalMs = 0;

    const reply = await mod.askBackendStream("q", snap(), [], { onToken: () => {} });

    expect(reply.source).toBe("unavailable (typed evidence hold missing canonical answer)");
    expect(reply.text.trim().length).toBeGreaterThan(0);
  });

  test("typed evidence hold rejects a mismatched request receipt", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async () => {
        const done = {
          answer: "must not be accepted",
          verification: {
            status: "unverified",
            authority: "ontology-query",
            checks_completed: 1,
            checks_total: 2,
            evidence_refs: ["evidence-1"],
            reason_code: "semantic_evidence_held",
          },
          semantic_receipt: {
            schema_version: "1.0.0",
            projection_id: "00000000-0000-0000-0000-000000000000",
            request_id: "00000000-0000-0000-0000-000000000000",
            disposition: "held",
            reason_code: "semantic_evidence_held",
            unavailable_reason: "authoritative_evidence_unavailable",
            plan_digest: `sha256:${"a".repeat(64)}`,
            execution_receipt_digest: `sha256:${"b".repeat(64)}`,
            execution_authority: false,
          },
        };
        return new Response(
          'event: token\ndata: {"delta":"unverified streamed draft"}\n\n' +
            `event: done\ndata: ${JSON.stringify(done)}\n\n`,
        );
      }),
    );
    const mod = await import("./backend");
    mod.fallbackTypewriter.intervalMs = 0;

    const reply = await mod.askBackendStream("q", snap(), [], { onToken: () => {} });

    expect(reply.source).toBe("unavailable (typed evidence hold receipt invalid)");
    expect(reply.text).not.toContain("unverified streamed draft");
    expect(reply.text).not.toContain("must not be accepted");
  });

  test("small incremental SSE delta bypasses cosmetic pacing", async () => {
    const answer = "ready";
    const body =
      `event: token\ndata: ${JSON.stringify({ delta: answer })}\n\n` +
      `event: done\ndata: ${JSON.stringify({ answer, model: "gpt-test" })}\n\n`;
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const timer = vi.spyOn(globalThis, "setTimeout");
    const mod = await import("./backend");
    mod.streamBurstPacer.intervalMs = 10_000;

    const deltas: string[] = [];
    const reply = await mod.askBackendStream("q", snap(), [], {
      onToken: (delta) => deltas.push(delta),
    });

    expect(deltas).toEqual([answer]);
    expect(reply.text).toBe(answer);
    expect(timer).not.toHaveBeenCalled();
  });

  test("returns on done without waiting for the server to close the stream", async () => {
    const answer = "terminal answer";
    let cancelled = false;
    const body = new TextEncoder().encode(
      `event: token\ndata: ${JSON.stringify({ delta: answer })}\n\n` +
      `event: done\ndata: ${JSON.stringify({ answer, model: "gpt-test" })}\n\n`,
    );
    const stream = new ReadableStream<Uint8Array>({
      start(controller) {
        controller.enqueue(body);
      },
      cancel() {
        cancelled = true;
        return new Promise<void>(() => undefined);
      },
    });
    vi.stubGlobal("fetch", vi.fn(async () => new Response(stream, { status: 200 })));
    const mod = await import("./backend");

    const reply = await mod.askBackendStream("q", snap(), [], { onToken: () => undefined });

    expect(reply.text).toBe(answer);
    expect(cancelled).toBe(true);
  }, 1_000);

  test("accepts CRLF-framed SSE from an intermediary", async () => {
    const answer = "CRLF stream completed";
    const body =
      `event: token\r\ndata: {"delta":"${answer}"}\r\n\r\n` +
      `event: done\r\ndata: {"answer":"${answer}","model":"gpt-test"}\r\n\r\n`;
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");
    mod.fallbackTypewriter.intervalMs = 0;

    const deltas: string[] = [];
    const reply = await mod.askBackendStream("q", snap(), [], {
      onToken: (delta) => deltas.push(delta),
    });

    expect(deltas.join("")).toBe(answer);
    expect(reply.text).toBe(answer);
    expect(reply.source).toBe("llm:gpt-test");
  });

  test("rejects an oversized SSE frame before parsing its data lines", async () => {
    const mod = await import("./backend");
    const { MAX_DECK_SSE_FRAME_CHARS } = await import("./backend-stream");
    const oversized = `event: token\ndata: ${"x".repeat(MAX_DECK_SSE_FRAME_CHARS)}\n\n`;
    vi.stubGlobal("fetch", vi.fn(async () => new Response(oversized, { status: 200 })));
    mod.fallbackTypewriter.intervalMs = 0;

    const reply = await mod.askBackendStream("q", snap(), [], {
      onToken: () => undefined,
    });

    expect(reply.source).toBe("unavailable (stream interrupted)");
  });

  test("flushes a UTF-8 code point split across network chunks", async () => {
    const prefix = new TextEncoder().encode('event: token\ndata: {"delta":"');
    const suffix = new TextEncoder().encode(
      '"}\n\nevent: done\ndata: {"answer":"한","model":"gpt-test"}\n\n',
    );
    const glyph = new TextEncoder().encode("한");
    const stream = new ReadableStream<Uint8Array>({
      start(controller) {
        controller.enqueue(new Uint8Array([...prefix, ...glyph.slice(0, 2)]));
        controller.enqueue(new Uint8Array([...glyph.slice(2), ...suffix]));
        controller.close();
      },
    });
    vi.stubGlobal("fetch", vi.fn(async () => new Response(stream, { status: 200 })));
    const mod = await import("./backend");
    mod.fallbackTypewriter.intervalMs = 0;

    const deltas: string[] = [];
    await mod.askBackendStream("q", snap(), [], { onToken: (delta) => deltas.push(delta) });

    expect(deltas.join("")).toBe("한");
  });

  test("retracts streamed tokens followed by an error frame", async () => {
    const body =
      'event: token\ndata: {"delta":"Partial answer"}\n\n' +
      'event: error\ndata: {"detail":"upstream reset"}\n\n';
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");
    mod.fallbackTypewriter.intervalMs = 0;

    const deltas: string[] = [];
    const revisions: string[] = [];
    const reply = await mod.askBackendStream("q", snap(), [], {
      onToken: (delta) => deltas.push(delta),
      onRevision: (answer) => revisions.push(answer),
    });

    expect(revisions).toContain("");
    expect(reply.text).toBe(
      "The conversation service became unavailable before a verified answer completed.",
    );
    expect(reply.source).toBe("unavailable (stream error)");
  });

  test("discards partial text when a structured content-policy error arrives", async () => {
    const body =
      'event: token\ndata: {"delta":"must not survive"}\n\n' +
      'event: error\ndata: {"code":"content_policy_block","stage":"output"}\n\n';
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");
    mod.fallbackTypewriter.intervalMs = 0;

    const reply = await mod.askBackendStream("q", snap(), [], { onToken: () => undefined });

    expect(reply.text).not.toContain("must not survive");
    expect(reply.source).toBe("unavailable (blocked by content policy)");
  });

  test("ignores every frame after the first terminal done event", async () => {
    const body =
      'event: token\ndata: {"seq":1,"delta":"Draft"}\n\n' +
      'event: done\ndata: {"seq":2,"answer":"Draft","model":"gpt-test"}\n\n' +
      'event: token\ndata: {"seq":3,"delta":" poisoned"}\n\n' +
      'event: error\ndata: {"seq":4,"detail":"late reset"}\n\n' +
      'event: done\ndata: {"seq":5,"answer":"Replaced answer","model":"other"}\n\n';
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");
    mod.fallbackTypewriter.intervalMs = 0;

    const deltas: string[] = [];
    const reply = await mod.askBackendStream("q", snap(), [], {
      onToken: (delta) => deltas.push(delta),
    });

    expect(deltas.join("")).toBe("Draft");
    expect(reply.text).toBe("Draft");
    expect(reply.source).toBe("llm:gpt-test");
  });

  test("returns bounded resource context from the terminal event", async () => {
    const resourceContext = {
      name: "db-current",
      resource_type: "postgresql-server",
      evidence_ref: "inventory:/subscriptions/test/resourceGroups/rg/providers/db/current",
    };
    const body = `event: done\ndata: ${JSON.stringify({
      answer: "Stopped database found.",
      model: "evidence-verifier",
      resource_context: resourceContext,
    })}\n\n`;
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");
    mod.fallbackTypewriter.intervalMs = 0;

    const reply = await mod.askBackendStream("q", snap(), [], {
      onToken: () => undefined,
    });

    expect(reply.resourceContext).toEqual(resourceContext);
  });

  test("returns a complete server-issued document artifact", async () => {
    const sourceRequestId = crypto.randomUUID();
    const documentRequestId = crypto.randomUUID();
    const artifact = {
      source_request_id: sourceRequestId,
      preview_markdown: "# FDAI conversation evidence report",
      expected_rows: 700,
      included_rows: 700,
      complete: true,
      sha256: "a".repeat(64),
      markdown_url: `/chat/documents/${sourceRequestId}/markdown`,
      pdf_url: `/chat/documents/${sourceRequestId}/pdf`,
    };
    const body = `event: done\ndata: ${JSON.stringify({
      answer: "The complete document is ready.",
      status: "action-draft",
      request_id: documentRequestId,
      action_draft: {},
      document_artifact: artifact,
    })}\n\n`;
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");

    const reply = await mod.askBackendStream("Create a document.", snap(), [], {
      onToken: () => undefined,
    });

    expect(reply.documentArtifact).toEqual(expect.objectContaining({
      includedRows: 700,
      complete: true,
      sha256: "a".repeat(64),
    }));
  });

  test("returns verified incident candidates from SSE and JSON terminal payloads", async () => {
    const incidentCandidates = {
      schema_version: 1,
      locale: "ko",
      candidates: [{
        incident_id: "INC-1",
        correlation_id: "corr-1",
        title: "Pod restart",
        severity: "high",
        status: "open",
        last_updated_at: "2026-08-04T00:01:00Z",
      }],
    };
    const body = `event: done\ndata: ${JSON.stringify({
      answer: "Choose an incident.",
      model: "evidence-verifier",
      incident_candidates: incidentCandidates,
    })}\n\n`;
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");

    const streamed = await mod.askBackendStream("q", snap(), [], { onToken: () => undefined });
    expect(streamed.incidentCandidates?.[0]).toMatchObject({
      incidentId: "INC-1",
      correlationId: "corr-1",
      locale: "ko",
    });

    vi.stubGlobal("fetch", vi.fn(async () => new Response(JSON.stringify({
      answer: "Choose an incident.",
      model: "evidence-verifier",
      incident_candidates: incidentCandidates,
    }), { status: 200 })));
    const json = await mod.askBackend("q", snap(), []);
    expect(json.incidentCandidates?.[0]?.title).toBe("Pod restart");
  });

  test("SSE transport prefers a valid artifact and rejects an invalid one", async () => {
    const artifact = {
      schema_version: 1,
      type: "line",
      data: [{ label: "2026-08-03", value: 150 }],
      evidence_refs: ["metering:llm-usage@example"],
    };
    const validBody = `event: done\ndata: ${JSON.stringify({
      answer: "fallback text",
      model: "evidence-verifier",
      chart_artifact: artifact,
    })}\n\n`;
    vi.stubGlobal("fetch", vi.fn(async () => new Response(validBody, { status: 200 })));
    const mod = await import("./backend");
    const valid = await mod.askBackendStream("q", snap(), [], { onToken: () => undefined });
    expect(valid.text).toContain("```chart");

    const invalidBody = `event: done\ndata: ${JSON.stringify({
      answer: "safe fallback text",
      model: "evidence-verifier",
      chart_artifact: { ...artifact, evidence_refs: [] },
    })}\n\n`;
    vi.stubGlobal("fetch", vi.fn(async () => new Response(invalidBody, { status: 200 })));
    const invalid = await mod.askBackendStream("q", snap(), [], { onToken: () => undefined });
    expect(invalid.text).toBe("safe fallback text");

    vi.stubGlobal("fetch", vi.fn(async () => new Response(JSON.stringify({
      answer: "untrusted chart text",
      model: "evidence-verifier",
      chart_artifact: artifact,
    }), { status: 200 })));
    const jsonReply = await mod.askBackend("q", snap(), []);
    expect(jsonReply.text).toContain("```chart");
    expect(jsonReply.text).not.toContain("untrusted chart text");

    vi.stubGlobal("fetch", vi.fn(async () => new Response(JSON.stringify({
      answer: "safe malformed fallback",
      model: "evidence-verifier",
      chart_artifact: { ...artifact, data: [{ label: "x", value: "150" }] },
    }), { status: 200 })));
    const malformed = await mod.askBackend("q", snap(), []);
    expect(malformed.text).toBe("safe malformed fallback");
  });

  test("SSE and JSON retain canonical text beside a verified mixed presentation", async () => {
    const ref = "subscription-health:test@2026-08-05T00:00:00Z";
    const verification = {
      status: "verified",
      authority: "server_subscription_health",
      checks_completed: 1,
      checks_total: 1,
      evidence_refs: [ref],
      reason_code: "subscription_health_grounded",
    };
    const presentation = {
      schema_version: 1,
      layout: "stack",
      evidence_refs: [ref],
      blocks: [{
        slot_id: "overview",
        kind: "summary",
        title: "Azure scope health",
        emphasis: "primary",
        collapsed: false,
        evidence_refs: [ref],
        data: { items: [{ label: "Resources checked", value: "454", tone: "neutral" }] },
      }],
    };
    const payload = {
      answer: "Canonical health fallback.",
      model: "evidence-verifier",
      verification,
      presentation_artifact: presentation,
    };
    const body = `event: done\ndata: ${JSON.stringify(payload)}\n\n`;
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");

    const streamed = await mod.askBackendStream("q", snap(), [], { onToken: () => undefined });
    expect(streamed.text).toBe("Canonical health fallback.");
    expect(streamed.presentationArtifact?.blocks[0]?.slotId).toBe("overview");

    vi.stubGlobal("fetch", vi.fn(async () => new Response(JSON.stringify(payload), { status: 200 })));
    const json = await mod.askBackend("q", snap(), []);
    expect(json.text).toBe("Canonical health fallback.");
    expect(json.presentationArtifact?.blocks[0]?.kind).toBe("summary");
  });

  test("returns bounded trajectory detail from the terminal event", async () => {
    const body = `event: done\ndata: ${JSON.stringify({
      answer: "Inventory complete.",
      model: "evidence-verifier",
      trajectory_detail: {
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
            redacted: true,
            output: '{"count":2}',
          },
        }],
        branches: [],
        milestones: [{
          message_id: "milestone-1",
          text: "Inventory complete",
          recorded_at: "2026-07-31T01:00:01Z",
        }],
        omitted: { activities: 0, branches: 0, milestones: 0 },
        truncated_outputs: 0,
      },
    })}\n\n`;
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");
    mod.fallbackTypewriter.intervalMs = 0;

    const reply = await mod.askBackendStream("q", snap(), [], { onToken: () => undefined });

    expect(reply.trajectoryDetail?.activities[0]?.execution?.output).toBe('{"count":2}');
    expect(reply.trajectoryDetail?.milestones[0]?.text).toBe("Inventory complete");
  });

  test("reduces progressive semantic evidence into a readable structured answer", async () => {
    const ref = "audit:1";
    const progress = vi.fn();
    const verification = {
      status: "verified",
      authority: "ontology-query",
      checks_completed: 1,
      checks_total: 1,
      evidence_refs: [ref],
      reason_code: "semantic_answer_verified",
      claims: [],
      failed_claim_ids: [],
    };
    const frames = [
      ["status", { seq: 1, phase: "accepted", label: "Semantic request accepted." }],
      ["status", { seq: 2, phase: "planning", label: "Waiting for a verified semantic plan." }],
      ["status", { seq: 3, phase: "evidence", label: "Evidence execution completed." }],
      ["verification", { seq: 4, phase: "verification", label: "Evidence verification completed." }],
      ["status", { seq: 5, phase: "presentation", label: "Operator answer prepared." }],
      ["done", {
        seq: 6,
        answer: "## Verified incident evidence\n\nReadable answer.",
        source: "ontology-query",
        conversation_context: {
          kind: "incident",
          incident_id: "incident-1",
          correlation_id: "correlation-1",
        },
        verification,
        answer_plan: {
          intent: "diagnosis",
          detail_level: "standard",
          format: "mixed",
          sections: ["verified_facts", "limitations", "next_safe_step"],
          evidence_requirement: "server_read_model",
          max_words: 500,
          discuss: "skip",
          explicit_overrides: [],
          preference_applied: false,
        },
        presentation_artifact: {
          schema_version: 1,
          layout: "stack",
          evidence_refs: [ref],
          blocks: [{
            slot_id: "overview",
            kind: "summary",
            title: "Verified incident evidence",
            emphasis: "primary",
            collapsed: false,
            evidence_refs: [ref],
            data: { items: [{ label: "Audit records", value: "1", tone: "neutral" }] },
          }],
        },
        trajectory_detail: {
          schema_version: 1,
          activities: [{
            activity_id: "semantic-query-evidence",
            kind: "query",
            status: "completed",
            label: "Verified semantic query evidence",
            completed: 1,
            total: 1,
            authority: "read_only",
            execution: {
              tool: "ontology-query",
              command: "semantic_query_outputs",
              input_kind: "query",
              redacted: true,
              output: '{"schema_version":1,"outputs":[{"node_id":"incident-evidence"}]}',
              output_truncated: false,
            },
          }],
          branches: [],
          milestones: [],
          omitted: { activities: 0, branches: 0, milestones: 0 },
          truncated_outputs: 0,
        },
      }],
    ] as const;
    const body = frames.map(([event, data]) =>
      `event: ${event}\ndata: ${JSON.stringify(data)}\n\n`
    ).join("");
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");

    const reply = await mod.askBackendStream("q", snap(), [], {
      onToken: () => undefined,
      onProgress: progress,
    });

    expect(progress.mock.calls.map(([value]) => value.phase)).toEqual([
      "accepted",
      "planning",
      "evidence",
      "verification",
      "presentation",
    ]);
    expect(reply.text).toBe("## Verified incident evidence\n\nReadable answer.");
    expect(reply.conversationBinding).toEqual({
      kind: "incident",
      incidentId: "incident-1",
      correlationId: "correlation-1",
    });
    expect(reply.presentationArtifact?.blocks[0]?.slotId).toBe("overview");
    expect(reply.answerPlan?.sections).toEqual([
      "verified_facts",
      "limitations",
      "next_safe_step",
    ]);
    expect(reply.trajectoryDetail?.activities[0]?.execution?.output).toContain(
      '"node_id":"incident-evidence"',
    );
  });

  test("treats an explicit interrupted event as a stopped turn", async () => {
    const body =
      'event: interrupted\ndata: {"seq":1,"detail":"chat turn interrupted"}\n\n';
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");
    mod.fallbackTypewriter.intervalMs = 0;

    const deltas: string[] = [];
    const reply = await mod.askBackendStream("q", snap(), [], {
      onToken: (delta) => deltas.push(delta),
    });

    expect(deltas).toEqual([]);
    expect(reply.text).toBe("Stopped before any answer arrived.");
    expect(reply.source).toBe("stopped");
  });

  test("does not release buffered draft text on an explicitly stopped turn", async () => {
    const body =
      'event: token\ndata: {"seq":1,"revision":0,"delta":"Draft"}\n\n' +
      'event: interrupted\ndata: {"seq":2,"detail":"chat turn interrupted"}\n\n';
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");
    const deltas: string[] = [];

    const reply = await mod.askBackendStream("q", snap(), [], {
      onToken: (delta) => deltas.push(delta),
    });

    expect(deltas).toEqual([]);
    expect(reply.text).toBe("Stopped before any answer arrived.");
    expect(reply.source).toBe("stopped");
  });

  test("does not infer ontology guidance when an empty stream ends in error", async () => {
    const body = 'event: error\ndata: {"detail":"upstream reset"}\n\n';
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");
    mod.fallbackTypewriter.intervalMs = 0;

    const deltas: string[] = [];
    const reply = await mod.askBackendStream(
      "온톨로지 데이터를 조회할수 있는 방법이 있어?",
      ontologySnap(),
      [],
      { onToken: (delta) => deltas.push(delta) },
    );

    expect(reply.source).toBe("unavailable (stream error)");
    expect(reply.text).toBe(
      "The conversation service became unavailable before a verified answer completed.",
    );
    expect(reply.citations).toEqual([]);
    expect(deltas.join("")).toBe(reply.text);
  });

  test("JSON transport returns one prompt-independent unavailable result", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async () => {
        throw new TypeError("network offline");
      }),
    );
    const mod = await import("./backend");

    const first = await mod.askBackend("list every failed resource", snap(), []);
    const second = await mod.askBackend("왜 실패했어?", ontologySnap(), []);

    expect(first).toEqual(second);
    expect(first).toEqual({
      text: "FDAI could not reach the conversation service. No answer was produced.",
      citations: [],
      followUps: [],
      source: "unavailable (offline)",
    });
  });

  test("applies one monotonic verified revision to the provisional answer", async () => {
    const frames = [
      ["status", { seq: 1, revision: 0, phase: "evidence_resolving", label: "Checking evidence" }],
      ["status", {
        seq: 2,
        revision: 0,
        phase: "generating",
        label: "Drafting answer",
        sources: [{
          kind: "operational",
          label: "Operational evidence",
          detail: "Memory pressure",
          side_effect_class: "read",
        }],
      }],
      ["activity", {
        seq: 3,
        revision: 0,
        activity_id: "health-sweep",
        kind: "health.querying",
        status: "running",
        label: "Checking Resource Health",
        detail: "24 of 128 resources",
        completed: 24,
        total: 128,
        authority: "azure.resource_health",
        observed_at: "2026-07-22T05:00:00Z",
        execution: {
          tool: "Azure CLI",
          command: "az monitor metrics list --resource /subscriptions/00000000-0000-0000-0000-000000000000",
          redacted: true,
          output: "{\"cost\": 6, \"value\": []}",
          output_truncated: false,
          exit_code: 0,
          started_at: "2026-07-22T05:00:00Z",
          completed_at: "2026-07-22T05:00:04Z",
          duration_ms: 4000,
        },
      }],
      ["milestone", {
        seq: 4,
        revision: 0,
        message_id: "candidate-summary",
        text: "Found seven candidates and started metric checks.",
        agent: "Bragi",
      }],
      ["token", { seq: 5, revision: 0, delta: "Unsupported draft" }],
      // Same sequence is a replay and MUST be ignored.
      ["token", { seq: 5, revision: 0, delta: " duplicate" }],
      ["provisional", { seq: 6, revision: 0, answer: "Unsupported draft" }],
      ["verification", {
        seq: 7,
        revision: 0,
        phase: "verifying",
        label: "Verifying answer",
        completed: 0,
        total: 1,
      }],
      ["verification", {
        seq: 8,
        revision: 0,
        phase: "corrected",
        label: "Verification corrected",
        completed: 1,
        total: 1,
      }],
      ["revision", {
        seq: 9,
        revision: 1,
        answer: "Verified canonical answer",
        status: "corrected",
      }],
      // A later frame carrying the same revision is stale and MUST be ignored.
      ["revision", {
        seq: 10,
        revision: 1,
        answer: "Stale replacement",
        status: "corrected",
      }],
      ["done", {
        seq: 11,
        revision: 1,
        answer: "Verified canonical answer",
        model: "gpt-test",
        latency_ms: 42,
        verification: {
          status: "corrected",
          authority: "server_read_model",
          checks_completed: 1,
          checks_total: 1,
          evidence_refs: ["incident:corr-1"],
          reason_code: "grounded_rca",
          claims: [{
            claim_id: "c001",
            kind: "id",
            text: "corr-1",
            span: { start: 0, end: 6 },
            raw_value: "corr-1",
            normalized_value: "corr-1",
            unit: null,
            anchors: ["correlation"],
            status: "supported",
            evidence_refs: ["incident:corr-1"],
            reason_code: null,
          }],
          failed_claim_ids: [],
          evidence_manifest: {
            schema_version: 1,
            manifest_id: "sha256:abc",
            authority: "server_read_model",
            route_id: "incidents",
            captured_at: "2026-07-15T00:00:00Z",
            complete: true,
            source_entry_count: 1,
            entries: [{
              ref: "incident:corr-1",
              path: "/incident/correlation_id",
              field: "correlation_id",
              kind: "id",
              raw_value: "corr-1",
              normalized_value: "corr-1",
              anchors: ["correlation"],
              aliases: ["incident id"],
            }],
          },
        },
      }],
    ] as const;
    const body = frames
      .map(([event, data]) => `event: ${event}\ndata: ${JSON.stringify(data)}\n\n`)
      .join("");
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");
    mod.fallbackTypewriter.intervalMs = 0;

    const deltas: string[] = [];
    const progress: string[] = [];
    let generatingSources: readonly { readonly kind: string; readonly label: string }[] = [];
    const revisions: Array<{ answer: string; revision: number; status: string }> = [];
    const activities: string[] = [];
    const activityCommands: string[] = [];
    const milestones: string[] = [];
    const callbackOrder: string[] = [];
    const reply = await mod.askBackendStream("q", snap(), [], {
      onToken: (delta) => {
        deltas.push(delta);
        callbackOrder.push("token");
      },
      onProgress: (item) => {
        progress.push(item.phase);
        if (item.phase === "generating") generatingSources = item.sources ?? [];
      },
      onActivity: (activity) => {
        activities.push(
          `${activity.activityId}:${activity.status}:${activity.completed}/${activity.total}`,
        );
        if (activity.execution) activityCommands.push(activity.execution.command);
      },
      onMilestone: (milestone) => milestones.push(`${milestone.agent}:${milestone.text}`),
      onRevision: (answer, revision, status) => {
        revisions.push({ answer, revision, status });
        callbackOrder.push("revision");
      },
    });

    expect(deltas).toEqual([]);
    expect(progress).toEqual([
      "evidence_resolving",
      "generating",
      "verifying",
      "corrected",
    ]);
    expect(generatingSources).toEqual([
      expect.objectContaining({
        kind: "operational",
        label: "Operational evidence",
      }),
    ]);
    expect(activities).toEqual(["health-sweep:running:24/128"]);
    expect(activityCommands).toEqual([
      "az monitor metrics list --resource /subscriptions/00000000-0000-0000-0000-000000000000",
    ]);
    expect(milestones).toEqual([
      "Bragi:Found seven candidates and started metric checks.",
    ]);
    expect(revisions).toEqual([
      { answer: "Verified canonical answer", revision: 1, status: "corrected" },
    ]);
    expect(callbackOrder).toEqual(["revision"]);
    expect(reply.text).toBe("Verified canonical answer");
    expect(reply.verification).toEqual({
      status: "corrected",
      authority: "server_read_model",
      checks_completed: 1,
      checks_total: 1,
      evidence_refs: ["incident:corr-1"],
      reason_code: "grounded_rca",
      claims: [{
        claim_id: "c001",
        kind: "id",
        text: "corr-1",
        span: { start: 0, end: 6 },
        raw_value: "corr-1",
        normalized_value: "corr-1",
        unit: null,
        anchors: ["correlation"],
        status: "supported",
        evidence_refs: ["incident:corr-1"],
        reason_code: null,
      }],
      failed_claim_ids: [],
      evidence_manifest: {
        schema_version: 1,
        manifest_id: "sha256:abc",
        authority: "server_read_model",
        route_id: "incidents",
        captured_at: "2026-07-15T00:00:00Z",
        complete: true,
        source_entry_count: 1,
        entries: [{
          ref: "incident:corr-1",
          path: "/incident/correlation_id",
          field: "correlation_id",
          kind: "id",
          raw_value: "corr-1",
          normalized_value: "corr-1",
          anchors: ["correlation"],
          aliases: ["incident id"],
        }],
      },
    });
  });

  test("downgrades malformed claim artifacts to unverified", async () => {
    const body = [
      'event: token\ndata: {"seq":1,"delta":"Draft 12"}\n\n',
      'event: done\ndata: {"seq":2,"answer":"Draft 12","model":"gpt-test",' +
        '"verification":{"status":"consistent","authority":"client_snapshot",' +
        '"checks_completed":1,"checks_total":1,"evidence_refs":[],' +
        '"reason_code":"screen_claims_supported","claims":"not-an-array",' +
        '"failed_claim_ids":[]}}\n\n',
    ].join("");
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");
    mod.fallbackTypewriter.intervalMs = 0;

    const reply = await mod.askBackendStream("q", snap(), [], { onToken: () => undefined });

    expect(reply.verification?.status).toBe("unverified");
    expect(reply.verification?.reason_code).toBe("malformed_verification_artifact");
  });

  test("reduces branch lifecycle and surfaces confirmed segments", async () => {
    const body = [
      'event: branch\ndata: {"seq":1,"revision":0,"branch_id":"req:tool",' +
        '"branch_kind":"tool","parent_branch_id":null,"status":"running",' +
        '"summary":"checking","started_at":"2026-07-27T01:00:00Z","evidence_refs":[]}\n\n',
      'event: token\ndata: {"seq":2,"revision":0,"delta":"Draft"}\n\n',
      'event: confirmed\ndata: {"seq":3,"revision":0,"segment_index":0,' +
        '"text":"Draft","status":"consistent","evidence_refs":[]}\n\n',
      'event: done\ndata: {"seq":4,"revision":0,"answer":"Draft","model":"gpt-test"}\n\n',
    ].join("");
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");
    const calls: string[] = [];

    const before = mod.streamProtocolMetricsSnapshot();
    const reply = await mod.askBackendStream("q", snap(), [], {
      onToken: () => calls.push("token"),
      onBranch: (branch) => calls.push(`branch:${branch.status}`),
      onConfirmed: (segment) => calls.push(`confirmed:${segment.status}`),
    });

    expect(calls).toEqual(["branch:running", "confirmed:consistent"]);
    expect(reply.confirmed?.text).toBe("Draft");
    expect(mod.streamProtocolMetricsSnapshot().confirmedSegments).toBe(
      before.confirmedSegments + 1,
    );
  });

  test("reveals receipt-bound confirmed segments before the matching terminal", async () => {
    let controller: ReadableStreamDefaultController<Uint8Array> | null = null;
    let requestId = "";
    const stream = new ReadableStream<Uint8Array>({
      start(startController) {
        controller = startController;
      },
    });
    vi.stubGlobal(
      "fetch",
      vi.fn(async (_input, init) => {
        requestId = (JSON.parse(String(init?.body)) as { request_id: string }).request_id;
        return new Response(stream, {
          status: 200,
          headers: { "content-type": "text/event-stream" },
        });
      }),
    );
    const mod = await import("./backend");
    const encoder = new TextEncoder();
    const calls: string[] = [];
    const abortController = new AbortController();
    const replyPromise = mod.askBackendStream("q", snap(), [], {
      onToken: (delta) => calls.push(`token:${delta}`),
      onConfirmed: (segment) => {
        calls.push(`confirmed:${segment.text}`);
      },
      signal: abortController.signal,
    });
    const waitForStreamTurn = async () => {
      await new Promise((resolve) => setTimeout(resolve, 0));
    };

    controller!.enqueue(encoder.encode(
      'event: token\ndata: {"seq":1,"revision":0,"delta":"Draft"}\n\n',
    ));
    await waitForStreamTurn();
    expect(calls).toEqual([]);
    while (!requestId) await waitForStreamTurn();

    const semanticReceipt = {
      schema_version: "1.0.0",
      projection_id: crypto.randomUUID(),
      request_id: requestId,
      disposition: "answered",
      reason_code: "semantic_answer_verified",
      semantic_route: "verified_query_plan",
      ontology_release_digest: `sha256:${"a".repeat(64)}`,
      principal_manifest_digest: `sha256:${"b".repeat(64)}`,
      plan_digest: `sha256:${"c".repeat(64)}`,
      execution_receipt_digest: `sha256:${"d".repeat(64)}`,
      execution_authority: false,
    };
    controller!.enqueue(encoder.encode(`event: confirmed\ndata: ${JSON.stringify({
      seq: 2,
      revision: 0,
      segment_index: 0,
      text: "Draft",
      status: "consistent",
      evidence_refs: [],
      semantic_receipt: semanticReceipt,
    })}\n\n`));
    for (let attempt = 0; attempt < 10 && calls.length === 0; attempt += 1) {
      await waitForStreamTurn();
    }
    expect(calls).toEqual(["confirmed:Draft"]);

    controller!.enqueue(encoder.encode(`event: done\ndata: ${JSON.stringify({
      seq: 3,
      revision: 0,
      answer: "Draft",
      model: "gpt-test",
      semantic_receipt: semanticReceipt,
      verification: verifiedEvidence(),
    })}\n\n`));
    controller!.close();

    const reply = await replyPromise;
    expect(calls).toEqual(["confirmed:Draft"]);
    expect(reply.source).toBe("llm:gpt-test");
    expect(reply.text).toBe("Draft");
  });

  test("retracts receipt-bound content when a later confirmed segment is not cumulative", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async (_input, init) => {
        const requestId = (JSON.parse(String(init?.body)) as { request_id: string }).request_id;
        const semanticReceipt = {
          schema_version: "1.0.0",
          projection_id: crypto.randomUUID(),
          request_id: requestId,
          disposition: "answered",
          reason_code: "semantic_answer_verified",
          semantic_route: "verified_query_plan",
          ontology_release_digest: `sha256:${"a".repeat(64)}`,
          principal_manifest_digest: `sha256:${"b".repeat(64)}`,
          plan_digest: `sha256:${"c".repeat(64)}`,
          execution_receipt_digest: `sha256:${"d".repeat(64)}`,
          execution_authority: false,
        };
        const body = [
          `event: confirmed\ndata: ${JSON.stringify({
            seq: 1,
            revision: 0,
            segment_index: 0,
            text: "Verified",
            status: "consistent",
            evidence_refs: [],
            semantic_receipt: semanticReceipt,
          })}\n\n`,
          `event: confirmed\ndata: ${JSON.stringify({
            seq: 2,
            revision: 0,
            segment_index: 1,
            text: "Different",
            status: "consistent",
            evidence_refs: [],
            semantic_receipt: semanticReceipt,
          })}\n\n`,
          `event: done\ndata: ${JSON.stringify({
            seq: 3,
            revision: 0,
            answer: "Verified",
            semantic_receipt: semanticReceipt,
          })}\n\n`,
        ].join("");
        return new Response(body, { status: 200 });
      }),
    );
    const mod = await import("./backend");
    mod.fallbackTypewriter.intervalMs = 0;
    const confirmations: string[] = [];
    const revisions: string[] = [];

    const reply = await mod.askBackendStream("q", snap(), [], {
      onToken: () => undefined,
      onConfirmed: (segment) => confirmations.push(segment.text),
      onRevision: (answer) => revisions.push(answer),
    });

    expect(confirmations).toEqual(["Verified"]);
    expect(revisions.at(-1)).toBe("");
    expect(reply.source).toBe("unavailable (confirmed stream mismatch)");
    expect(reply.text).not.toContain("Different");
  });

  test("retracts confirmed content when terminal verification is unverified", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async (_input, init) => {
        const requestId = (JSON.parse(String(init?.body)) as { request_id: string }).request_id;
        const semanticReceipt = {
          schema_version: "1.0.0",
          projection_id: crypto.randomUUID(),
          request_id: requestId,
          disposition: "answered",
          reason_code: "semantic_answer_verified",
          semantic_route: "verified_query_plan",
          ontology_release_digest: `sha256:${"a".repeat(64)}`,
          principal_manifest_digest: `sha256:${"b".repeat(64)}`,
          plan_digest: `sha256:${"c".repeat(64)}`,
          execution_receipt_digest: `sha256:${"d".repeat(64)}`,
          execution_authority: false,
        };
        const body = [
          `event: confirmed\ndata: ${JSON.stringify({
            seq: 1,
            revision: 0,
            segment_index: 0,
            text: "Verified",
            status: "consistent",
            evidence_refs: ["evidence-1"],
            semantic_receipt: semanticReceipt,
          })}\n\n`,
          `event: done\ndata: ${JSON.stringify({
            seq: 2,
            revision: 0,
            answer: "Verified",
            semantic_receipt: semanticReceipt,
            verification: {
              ...verifiedEvidence(["evidence-2"]),
              status: "unverified",
            },
          })}\n\n`,
        ].join("");
        return new Response(body, { status: 200 });
      }),
    );
    const mod = await import("./backend");
    mod.fallbackTypewriter.intervalMs = 0;

    const reply = await mod.askBackendStream("q", snap(), [], {
      onToken: () => undefined,
      onConfirmed: () => undefined,
    });

    expect(reply.source).toBe("unavailable (confirmed verification mismatch)");
    expect(reply.confirmed).toBeUndefined();
  });

  test("ignores a conflicting confirmed frame with the same revision", async () => {
    const body = [
      'event: token\ndata: {"seq":1,"revision":0,"delta":"Draft"}\n\n',
      'event: confirmed\ndata: {"seq":2,"revision":0,"segment_index":0,' +
        '"text":"Canonical","status":"consistent","evidence_refs":[]}\n\n',
      'event: confirmed\ndata: {"seq":3,"revision":0,"segment_index":0,' +
        '"text":"Conflicting duplicate","status":"consistent","evidence_refs":[]}\n\n',
      'event: done\ndata: {"seq":4,"revision":0,"answer":"Canonical",' +
        '"model":"gpt-test"}\n\n',
    ].join("");
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");
    const confirmations: string[] = [];
    const before = mod.streamProtocolMetricsSnapshot();

    const reply = await mod.askBackendStream("q", snap(), [], {
      onToken: () => undefined,
      onConfirmed: (segment) => confirmations.push(segment.text),
    });

    expect(confirmations).toEqual(["Canonical"]);
    expect(reply.confirmed?.text).toBe("Canonical");
    expect(mod.streamProtocolMetricsSnapshot().confirmedSegments).toBe(
      before.confirmedSegments + 1,
    );
  });

  test("accepts later confirmed segments from the same revision", async () => {
    const body = [
      'event: confirmed\ndata: {"seq":1,"revision":0,"segment_index":0,' +
        '"text":"Draft","status":"consistent","evidence_refs":[]}\n\n',
      'event: confirmed\ndata: {"seq":2,"revision":0,"segment_index":1,' +
        '"text":"Draft with evidence","status":"consistent","evidence_refs":[]}\n\n',
      'event: done\ndata: {"seq":3,"revision":0,"answer":"Draft with evidence",' +
        '"model":"gpt-test"}\n\n',
    ].join("");
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");
    const confirmations: string[] = [];
    const before = mod.streamProtocolMetricsSnapshot();

    const reply = await mod.askBackendStream("q", snap(), [], {
      onToken: () => undefined,
      onConfirmed: (segment) => confirmations.push(segment.text),
    });

    expect(confirmations).toEqual(["Draft with evidence"]);
    expect(reply.confirmed?.text).toBe("Draft with evidence");
    expect(mod.streamProtocolMetricsSnapshot().confirmedSegments).toBe(
      before.confirmedSegments + 2,
    );
  });

  test("ignores token and confirmed frames from a stale revision", async () => {
    const body = [
      'event: token\ndata: {"seq":1,"revision":0,"delta":"Draft"}\n\n',
      'event: revision\ndata: {"seq":2,"revision":1,"answer":"Canonical",' +
        '"status":"corrected"}\n\n',
      'event: token\ndata: {"seq":3,"revision":0,"delta":" stale"}\n\n',
      'event: confirmed\ndata: {"seq":4,"revision":0,"segment_index":0,' +
        '"text":"Stale confirmation","status":"consistent","evidence_refs":[]}\n\n',
      'event: done\ndata: {"seq":5,"revision":1,"answer":"Canonical",' +
        '"model":"gpt-test"}\n\n',
    ].join("");
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");
    mod.fallbackTypewriter.intervalMs = 0;
    const deltas: string[] = [];
    const confirmations: string[] = [];

    const reply = await mod.askBackendStream("q", snap(), [], {
      onToken: (delta) => deltas.push(delta),
      onConfirmed: (segment) => confirmations.push(segment.text),
    });

    expect(deltas).toEqual([]);
    expect(confirmations).toEqual([]);
    expect(reply.text).toBe("Canonical");
    expect(reply.confirmed).toBeUndefined();
  });

  test("ignores a stale receipt-bound confirmation after a newer confirmation", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async (_input, init) => {
        const requestId = (JSON.parse(String(init?.body)) as { request_id: string }).request_id;
        const semanticReceipt = {
          schema_version: "1.0.0",
          projection_id: crypto.randomUUID(),
          request_id: requestId,
          disposition: "answered",
          reason_code: "semantic_answer_verified",
          semantic_route: "verified_query_plan",
          ontology_release_digest: `sha256:${"a".repeat(64)}`,
          principal_manifest_digest: `sha256:${"b".repeat(64)}`,
          plan_digest: `sha256:${"c".repeat(64)}`,
          execution_receipt_digest: `sha256:${"d".repeat(64)}`,
          execution_authority: false,
        };
        const body = [
          'event: revision\ndata: {"seq":1,"revision":1,"answer":"Canonical",' +
            '"status":"corrected"}\n\n',
          `event: confirmed\ndata: ${JSON.stringify({
            seq: 2,
            revision: 1,
            segment_index: 0,
            text: "Canonical",
            status: "corrected",
            evidence_refs: [],
            semantic_receipt: semanticReceipt,
          })}\n\n`,
          `event: confirmed\ndata: ${JSON.stringify({
            seq: 3,
            revision: 0,
            segment_index: 0,
            text: "Stale",
            status: "consistent",
            evidence_refs: [],
            semantic_receipt: semanticReceipt,
          })}\n\n`,
          `event: done\ndata: ${JSON.stringify({
            seq: 4,
            revision: 1,
            answer: "Canonical",
            semantic_receipt: semanticReceipt,
            verification: verifiedEvidence(),
          })}\n\n`,
        ].join("");
        return new Response(body, { status: 200 });
      }),
    );
    const mod = await import("./backend");
    const confirmations: string[] = [];

    const reply = await mod.askBackendStream("q", snap(), [], {
      onToken: () => undefined,
      onConfirmed: (segment) => confirmations.push(segment.text),
    });

    expect(confirmations).toEqual(["Canonical"]);
    expect(reply.text).toBe("Canonical");
    expect(reply.confirmed?.text).toBe("Canonical");
  });

  test("rejects a confirmed frame carrying another request receipt", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async (_input, init) => {
        const requestId = (JSON.parse(String(init?.body)) as { request_id: string }).request_id;
        const receipt = (boundRequestId: string) => ({
          schema_version: "1.0.0",
          projection_id: crypto.randomUUID(),
          request_id: boundRequestId,
          disposition: "answered",
          reason_code: "semantic_answer_verified",
          semantic_route: "verified_query_plan",
          ontology_release_digest: `sha256:${"a".repeat(64)}`,
          principal_manifest_digest: `sha256:${"b".repeat(64)}`,
          plan_digest: `sha256:${"c".repeat(64)}`,
          execution_receipt_digest: `sha256:${"d".repeat(64)}`,
          execution_authority: false,
        });
        const body = [
          `event: confirmed\ndata: ${JSON.stringify({
            seq: 1,
            revision: 0,
            segment_index: 0,
            text: "Cross-request",
            status: "consistent",
            evidence_refs: [],
            semantic_receipt: receipt(crypto.randomUUID()),
          })}\n\n`,
          `event: done\ndata: ${JSON.stringify({
            seq: 2,
            revision: 0,
            answer: "Canonical",
            semantic_receipt: receipt(requestId),
          })}\n\n`,
        ].join("");
        return new Response(body, { status: 200 });
      }),
    );
    const mod = await import("./backend");
    mod.fallbackTypewriter.intervalMs = 0;
    const confirmations: string[] = [];

    const reply = await mod.askBackendStream("q", snap(), [], {
      onToken: () => undefined,
      onConfirmed: (segment) => confirmations.push(segment.text),
    });

    expect(confirmations).toEqual([]);
    expect(reply.source).toBe("unavailable (confirmed receipt mismatch)");
    expect(reply.confirmed).toBeUndefined();
  });

  test("accepts a corrected confirmation with its new verified receipt", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async (_input, init) => {
        const requestId = (JSON.parse(String(init?.body)) as { request_id: string }).request_id;
        const receipt = (suffix: string) => ({
          schema_version: "1.0.0",
          projection_id: crypto.randomUUID(),
          request_id: requestId,
          disposition: "answered",
          reason_code: "semantic_answer_verified",
          semantic_route: "verified_query_plan",
          ontology_release_digest: `sha256:${"a".repeat(64)}`,
          principal_manifest_digest: `sha256:${"b".repeat(64)}`,
          plan_digest: `sha256:${suffix.repeat(64)}`,
          execution_receipt_digest: `sha256:${"d".repeat(64)}`,
          execution_authority: false,
        });
        const initialReceipt = receipt("c");
        const correctedReceipt = receipt("e");
        const body = [
          `event: confirmed\ndata: ${JSON.stringify({
            seq: 1,
            revision: 0,
            segment_index: 0,
            text: "Draft",
            status: "consistent",
            evidence_refs: [],
            semantic_receipt: initialReceipt,
          })}\n\n`,
          'event: revision\ndata: {"seq":2,"revision":1,"answer":"Canonical",' +
            '"status":"corrected"}\n\n',
          `event: confirmed\ndata: ${JSON.stringify({
            seq: 3,
            revision: 1,
            segment_index: 0,
            text: "Canonical",
            status: "corrected",
            evidence_refs: [],
            semantic_receipt: correctedReceipt,
          })}\n\n`,
          `event: done\ndata: ${JSON.stringify({
            seq: 4,
            revision: 1,
            answer: "Canonical",
            semantic_receipt: correctedReceipt,
            verification: verifiedEvidence(),
          })}\n\n`,
        ].join("");
        return new Response(body, { status: 200 });
      }),
    );
    const mod = await import("./backend");
    const confirmations: string[] = [];
    const revisions: string[] = [];

    const reply = await mod.askBackendStream("q", snap(), [], {
      onToken: () => undefined,
      onConfirmed: (segment) => confirmations.push(segment.text),
      onRevision: (answer) => revisions.push(answer),
    });

    expect(confirmations).toEqual(["Draft", "Canonical"]);
    expect(revisions[0]).toBe("");
    expect(reply.text).toBe("Canonical");
    expect(reply.confirmed?.text).toBe("Canonical");
  });

  test.each([
    [
      "revision",
      'event: revision\ndata: {"seq":1,"revision":1,"answer":"Canonical A",' +
        '"status":"corrected"}\n\n',
    ],
    [
      "confirmation",
      'event: confirmed\ndata: {"seq":1,"revision":0,"segment_index":0,' +
        '"text":"Canonical A","status":"consistent","evidence_refs":[]}\n\n',
    ],
  ])("rejects a terminal that conflicts with its %s", async (_name, prefix) => {
    const body =
      prefix +
      'event: done\ndata: {"seq":2,"revision":1,"answer":"Canonical B",' +
        '"model":"gpt-test"}\n\n';
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");

    const reply = await mod.askBackendStream("q", snap(), [], {
      onToken: () => undefined,
    });

    expect(reply.source).toBe("unavailable (terminal canonical answer mismatch)");
    expect(reply.text).not.toContain("Canonical B");
  });

  test("rejects matching revision text with a mismatched terminal revision", async () => {
    const body =
      'event: revision\ndata: {"seq":1,"revision":1,"answer":"Canonical",' +
        '"status":"corrected"}\n\n' +
      'event: done\ndata: {"seq":2,"revision":2,"answer":"Canonical",' +
        '"model":"gpt-test"}\n\n';
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");

    const reply = await mod.askBackendStream("q", snap(), [], {
      onToken: () => undefined,
    });

    expect(reply.source).toBe("unavailable (terminal canonical answer mismatch)");
  });

  test("rejects matching token text with a mismatched terminal revision", async () => {
    const body =
      'event: token\ndata: {"seq":1,"revision":0,"delta":"Canonical"}\n\n' +
      'event: done\ndata: {"seq":2,"revision":1,"answer":"Canonical",' +
        '"model":"gpt-test"}\n\n';
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");
    const deltas: string[] = [];

    const reply = await mod.askBackendStream("q", snap(), [], {
      onToken: (delta) => deltas.push(delta),
    });

    expect(deltas.join("")).not.toContain("Canonical");
    expect(reply.source).toBe("unavailable (terminal canonical answer mismatch)");
  });

  test("fails closed when a terminal stream has a sequence gap", async () => {
    const body = [
      'event: token\ndata: {"seq":1,"revision":0,"delta":"Draft"}\n\n',
      'event: done\ndata: {"seq":3,"revision":0,"answer":"Draft","model":"gpt-test"}\n\n',
    ].join("");
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");
    const before = mod.streamProtocolMetricsSnapshot();

    const reply = await mod.askBackendStream("q", snap(), [], { onToken: () => undefined });

    expect(reply.source).toBe("unavailable (sequence gap)");
    expect(reply.verification).toBeUndefined();
    const after = mod.streamProtocolMetricsSnapshot();
    expect(after.sequenceGaps).toBe(before.sequenceGaps + 1);
    expect(after.partialTerminals).toBe(before.partialTerminals);
  });

  test.each([
    [
      "mismatched request binding",
      { v: 1, request_id: "another-request", seq: 1 },
      "unavailable (stream request mismatch)",
    ],
    [
      "missing required sequence",
      { v: 1, request_id: "REQUEST_ID" },
      "unavailable (missing stream sequence)",
    ],
  ])("fails closed on a v1 %s", async (_name, frame, expectedSource) => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async (_input, init) => {
        const request = JSON.parse(String(init?.body)) as { request_id: string };
        const payload = {
          ...frame,
          request_id: frame.request_id === "REQUEST_ID"
            ? request.request_id
            : frame.request_id,
          answer: "must not be accepted",
          model: "gpt-test",
        };
        return new Response(`event: done\ndata: ${JSON.stringify(payload)}\n\n`, {
          status: 200,
        });
      }),
    );
    const mod = await import("./backend");
    const before = mod.streamProtocolMetricsSnapshot();

    const reply = await mod.askBackendStream("q", snap(), [], { onToken: () => undefined });

    expect(reply.source).toBe(expectedSource);
    expect(reply.verification).toBeUndefined();
    expect(mod.streamProtocolMetricsSnapshot().protocolErrors).toBe(
      before.protocolErrors + 1,
    );
  });

  test("fails closed on malformed JSON without releasing buffered text", async () => {
    const body = [
      'event: token\ndata: {"seq":1,"revision":0,"delta":"Draft"}\n\n',
      'event: done\ndata: {"seq":2,"answer":\n\n',
      'event: done\ndata: {"seq":3,"answer":"must not be accepted"}\n\n',
    ].join("");
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");
    const before = mod.streamProtocolMetricsSnapshot();

    const deltas: string[] = [];
    const reply = await mod.askBackendStream("q", snap(), [], {
      onToken: (delta) => deltas.push(delta),
    });

    expect(reply.text).toBe(
      "FDAI rejected an inconsistent conversation response. No answer was accepted.",
    );
    expect(reply.source).toBe("unavailable (malformed stream frame)");
    expect(deltas.join("")).toBe(reply.text);
    expect(deltas.join("")).not.toContain("Draft");
    expect(reply.verification).toBeUndefined();
    const after = mod.streamProtocolMetricsSnapshot();
    expect(after.protocolErrors).toBe(before.protocolErrors + 1);
    expect(after.partialTerminals).toBe(before.partialTerminals);
  });

  test("keeps a direct greeting free of snapshot citations and query metadata", async () => {
    const body = [
      'event: done\ndata: {"seq":1,"answer":"Hello.",' +
        '"source":"semantic-direct-response",' +
        '"answer_plan":{"intent":"greeting","detail_level":"brief",' +
        '"format":"prose","sections":["greeting","next_step"],' +
        '"evidence_requirement":"none","max_words":80,"discuss":"skip",' +
        '"explicit_overrides":[],"preference_applied":false}}\n\n',
    ].join("");
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");

    const progress = vi.fn();
    const activity = vi.fn();
    const reply = await mod.askBackendStream("hello", snap(), [], {
      onToken: () => undefined,
      onProgress: progress,
      onActivity: activity,
    });

    expect(reply.source).toBe("semantic-direct-response");
    expect(reply.citations).toEqual([]);
    expect(reply.answerPlan?.intent).toBe("greeting");
    expect(reply.verification).toBeUndefined();
    expect(reply.trajectoryDetail).toBeUndefined();
    expect(progress).not.toHaveBeenCalled();
    expect(activity).not.toHaveBeenCalled();
  });

});

  test("bounds progress text before rendering it", async () => {
    const oversized = "x".repeat(513);
    const body = [
      `event: status\ndata: ${JSON.stringify({ phase: oversized, label: oversized })}\n\n`,
      'event: done\ndata: {"answer":"ready","model":"gpt-test"}\n\n',
    ].join("");
    vi.stubGlobal("fetch", vi.fn(async () => new Response(body, { status: 200 })));
    const mod = await import("./backend");
    const progress = vi.fn();

    await mod.askBackendStream("q", snap(), [], {
      onToken: () => undefined,
      onProgress: progress,
    });

    expect(progress).toHaveBeenCalledWith({
      phase: "status",
      label: "Checking answer",
      completed: null,
      total: null,
      sources: [],
    });
  });
