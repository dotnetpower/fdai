// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/**
 * Isolated test for the FE view-context builder that ships alongside every
 * chat request. Exercises the wiring - `_user` from getDeckUser() and
 * `_route_actions` from ROUTE_ACTION_HINTS - without going through fetch.
 * We import the module and read the wire the sole way that keeps things
 * unit-testable: via mocked fetch that captures the request body.
 */
import { afterEach, describe, expect, test, vi } from "vitest";
import type { ViewSnapshot } from "./context";
import { askBackend } from "./backend";
import { healthUrl, requestHeaders } from "./backend-endpoints";
import { createBackendHealthProbe } from "./backend-health";
import {
  citationsForAdvisoryResponse,
  citationsForVerification,
  createBackendRequestPayload,
  snapshotCitations,
} from "./backend-context";
import { parseRouter } from "./backend-normalizers";
import { setChatAuth } from "./auth";
import { resetConsolePreferences, setConsolePreference } from "../preferences";
import type { BackendTurn } from "./backend-types";

async function callAskAndCaptureBody(
  snap: ViewSnapshot | null,
  sessionId?: string,
  binding?: import("./open-deck").IncidentConversationBinding,
  targetAgent?: string,
) {
  const capture: { body?: string } = {};
  const fetchMock = vi.fn(async (_url: string, init?: RequestInit) => {
    capture.body = String(init?.body ?? "");
    return new Response(
      JSON.stringify({ answer: "ok", model: "m", latency_ms: 1 }),
      { status: 200, headers: { "content-type": "application/json" } },
    );
  });
  vi.stubGlobal("fetch", fetchMock);
  await askBackend("hi", snap, [], sessionId, binding, targetAgent);
  return capture.body
    ? (JSON.parse(capture.body) as {
        view_context?: Record<string, unknown>;
      })
    : null;
}

function liveSnap(): ViewSnapshot {
  return {
    routeId: "live",
    routeLabel: "Live cockpit",
    headline: "60 tiles",
    capturedAt: "2026-07-06T11:00:00+00:00",
    facts: [],
    records: {},
  };
}

describe("viewContextWithUser wiring", () => {
  test("discussion mode is explicit and ordinary serialization is unchanged", () => {
    const ordinary = createBackendRequestPayload("Compare agent evidence.", null, [], "session");
    expect(ordinary).not.toHaveProperty("presentation_mode");
    const discussion = createBackendRequestPayload(
      "Compare agent evidence.", null, [], "session", undefined, undefined, undefined,
      undefined, undefined, undefined, "t1", "agent_discussion",
    );
    expect(discussion).toMatchObject({
      presentation_mode: "agent_discussion", conversation_model_tier: "t1",
    });
    expect(discussion).not.toHaveProperty("execution_authority");
    expect(discussion).not.toHaveProperty("view_context");
    expect(discussion).not.toHaveProperty("conversation_context");
    expect(() => createBackendRequestPayload(
      "Compare agent evidence.", null, [], "session", undefined, undefined,
      [{ id: "image-one", name: "image.png", media_type: "image/png", data_url: "data:image/png;base64,test" }],
      undefined, undefined, undefined, "t1", "agent_discussion",
    )).toThrow("cannot carry attachments");
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    setChatAuth(null);
    resetConsolePreferences();
  });

  test("attaches _route_actions for a known route", async () => {
    const parsed = await callAskAndCaptureBody(liveSnap());
    const ctx = parsed?.view_context ?? {};
    expect(typeof ctx._route_actions).toBe("string");
    expect(String(ctx._route_actions).toLowerCase()).toContain("live cockpit");
    expect(ctx._console_security_posture).toMatchObject({
      execution_authority: false,
      verification_routes: expect.arrayContaining(["/code-security"]),
    });
  });

  test("describes Console approval decisions without implying execution", async () => {
    const parsed = await callAskAndCaptureBody({
      ...liveSnap(),
      routeId: "hil-queue",
      routeLabel: "Approvals",
    });
    const hint = String(parsed?.view_context?._route_actions);
    expect(hint).toContain("FDAI Console");
    expect(hint).toContain("never executes");
    expect(hint).not.toContain("never in this console");
  });

  test("omits _route_actions for a route without a hint", async () => {
    const parsed = await callAskAndCaptureBody({
      ...liveSnap(),
      routeId: "no-such-route",
      routeLabel: "Custom",
    });
    const ctx = parsed?.view_context ?? {};
    expect(ctx._route_actions).toBeUndefined();
  });

  test("null snapshot -> no _route_actions", async () => {
    const parsed = await callAskAndCaptureBody(null);
    const ctx = parsed?.view_context ?? {};
    expect(ctx._route_actions).toBeUndefined();
  });

  test("does not forward an incomplete context identity", async () => {
    const parsed = await callAskAndCaptureBody({
      ...liveSnap(),
      contextIdentity: {
        kind: "screen",
        screenId: "live",
        resourceIds: ["resource-a"],
        selectionToken: "context-selection:token",
        principalId: "operator-1",
        principalScopeDigest: "sha256:" + "a".repeat(64),
        ontologyReleaseDigest: "sha256:" + "b".repeat(64),
        sourceGeneration: "generation-1",
        selectionDigest: "sha256:" + "c".repeat(64),
        complete: false as unknown as true,
      },
    });
    expect((parsed as Record<string, unknown>).conversation_context).toBeUndefined();
  });

  test("forwards only the opaque server selection token", async () => {
    const parsed = await callAskAndCaptureBody({
      ...liveSnap(),
      contextIdentity: {
        kind: "screen",
        screenId: "ontology-instances",
        resourceIds: ["resource-a", "resource-b"],
        selectionToken: "context-selection:opaque",
        principalId: "operator-1",
        principalScopeDigest: "sha256:" + "a".repeat(64),
        ontologyReleaseDigest: "sha256:" + "b".repeat(64),
        sourceGeneration: "generation-1",
        selectionDigest: "sha256:" + "c".repeat(64),
        complete: true,
      },
    });
    expect((parsed as Record<string, unknown>).conversation_context).toEqual({
      kind: "screen",
      selection_token: "context-selection:opaque",
    });
  });

  test("never spreads contextIdentity or its capability metadata into the narrator view_context", async () => {
    const parsed = await callAskAndCaptureBody({
      ...liveSnap(),
      contextIdentity: {
        kind: "screen",
        screenId: "ontology-instances",
        resourceIds: ["resource-a", "resource-b"],
        selectionToken: "context-selection:opaque",
        principalId: "operator-1",
        principalScopeDigest: "sha256:" + "a".repeat(64),
        ontologyReleaseDigest: "sha256:" + "b".repeat(64),
        sourceGeneration: "generation-1",
        selectionDigest: "sha256:" + "c".repeat(64),
        complete: true,
      },
    });
    const ctx = parsed?.view_context ?? {};
    expect(ctx).not.toHaveProperty("contextIdentity");
    expect(JSON.stringify(ctx)).not.toContain("operator-1");
    expect(JSON.stringify(ctx)).not.toContain("principalScopeDigest");
    expect(JSON.stringify(ctx)).not.toContain("selectionDigest");
  });

  test("keeps the current screen path when the panel snapshot is unavailable", async () => {
    vi.stubGlobal("window", { location: { pathname: "/workflow-builder" } });
    const parsed = await callAskAndCaptureBody(null);
    const ctx = parsed?.view_context ?? {};
    expect(ctx._screen_path).toBe("/workflow-builder");
  });

  test("attaches _locale from the active i18n setting", async () => {
    const parsed = await callAskAndCaptureBody(liveSnap());
    const ctx = parsed?.view_context ?? {};
    // Default is 'en' - byte-identical default for English operators.
    expect((parsed as Record<string, unknown>).locale).toBe("en");
    expect(ctx._locale).toBe("en");
  });

  test("uses English for an English prompt when the Console language is Korean", async () => {
    const i18n = await import("../i18n");
    i18n.setLocale("ko");
    try {
      const parsed = await callAskAndCaptureBody(liveSnap());
      const ctx = parsed?.view_context ?? {};
      expect((parsed as Record<string, unknown>).locale).toBe("en");
      expect(ctx._locale).toBe("en");
    } finally {
      i18n.setLocale("en");
    }
  });

  test("uses Korean for a Korean prompt when the Console default is English", () => {
    const payload = createBackendRequestPayload(
      "ca-example-core가 갑자기 왜 느려졌어?",
      liveSnap(),
      [],
      "session-42",
    );

    expect(payload.locale).toBe("ko");
    expect((payload.view_context as Record<string, unknown>)._locale).toBe("ko");
  });

  test("uses Korean for a mixed prompt that contains Korean", () => {
    const payload = createBackendRequestPayload(
      "Please check 이 리소스의 current status",
      liveSnap(),
      [],
      "session-42",
    );

    expect(payload.locale).toBe("ko");
    expect((payload.view_context as Record<string, unknown>)._locale).toBe("ko");
  });

  test("sends the stable backend session id", async () => {
    const parsed = await callAskAndCaptureBody(liveSnap(), "session-42");
    expect((parsed as Record<string, unknown>).session_id).toBe("session-42");
  });

  test("sends a bounded recent history window with explicit source accounting", () => {
    const history = Array.from({ length: 14 }, (_, index): BackendTurn => ({
      role: index % 2 === 0 ? "user" : "assistant",
      content: `${index}:` + "x".repeat(8_100),
    }));

    const payload = createBackendRequestPayload("Continue.", null, history, "session-42");
    const sent = payload.history as BackendTurn[];

    expect(payload.history_total_count).toBe(14);
    expect(sent).toHaveLength(12);
    expect(sent[0]?.content.startsWith("2:")).toBe(true);
    expect(sent.every((turn) => turn.content.length === 8_000)).toBe(true);
  });

  test("binds a supplied request UUID to Operator idempotency", () => {
    const requestId = "00000000-0000-0000-0000-000000000000";
    const payload = createBackendRequestPayload(
      "status",
      liveSnap(),
      [],
      "session-42",
      requestId,
    );

    expect(payload.request_id).toBe(requestId);
    expect(payload.idempotency_key).toBe(requestId);
  });

  test("carries a handover goal for server-side agent binding", () => {
    const goalId = "a".repeat(64);
    const payload = createBackendRequestPayload(
      "What should I document?",
      liveSnap(),
      [],
      "session-42",
      undefined,
      undefined,
      undefined,
      "Muninn",
      undefined,
      goalId,
    );

    expect(payload.handover_goal_id).toBe(goalId);
    expect(payload.target_agent).toBe("Muninn");
  });

  test("requests model traces only after the default-off preference is enabled", () => {
    const disabled = createBackendRequestPayload("status", liveSnap(), [], "session-42");
    setConsolePreference("showModelTrace", true);
    const enabled = createBackendRequestPayload("status", liveSnap(), [], "session-42");

    expect(disabled.include_model_trace).toBeUndefined();
    expect(enabled.include_model_trace).toBe(true);
  });

  test("sends an explicit conversation model tier without changing Auto requests", () => {
    const automatic = createBackendRequestPayload("status", liveSnap(), [], "session-42");
    const t2 = createBackendRequestPayload(
      "status",
      liveSnap(),
      [],
      "session-42",
      undefined,
      undefined,
      undefined,
      undefined,
      undefined,
      undefined,
      "t2",
    );

    expect(automatic.conversation_model_tier).toBeUndefined();
    expect(t2.conversation_model_tier).toBe("t2");
  });

  test("sends the incident binding as structured conversation context", async () => {
    const parsed = await callAskAndCaptureBody(liveSnap(), "session-42", {
      kind: "incident",
      incidentId: "INC-selected",
      correlationId: "corr-selected",
      selectedAgent: "Var",
    });

    expect((parsed as Record<string, unknown>).conversation_context).toEqual({
      kind: "incident",
      incident_id: "INC-selected",
      correlation_id: "corr-selected",
      selected_agent: "Var",
    });
  });

  test("reuses the latest verified assistant incident binding for follow-up turns", () => {
    const payload = createBackendRequestPayload("Regenerate this answer", liveSnap(), [
      { role: "user", content: "Investigate this incident" },
      {
        role: "assistant",
        content: "Verified incident evidence",
        conversationBinding: {
          kind: "incident",
          incidentId: "incident-1",
          correlationId: "correlation-1",
        },
      },
    ], "session-42");

    expect(payload.conversation_context).toEqual({
      kind: "incident",
      incident_id: "incident-1",
      correlation_id: "correlation-1",
    });
  });

  test("sends the persistent target for a plain agent conversation", async () => {
    const parsed = await callAskAndCaptureBody(
      liveSnap(),
      "session-heimdall",
      undefined,
      "Heimdall",
    );

    expect((parsed as Record<string, unknown>).target_agent).toBe("Heimdall");
  });

  test("sends the latest assistant resource as bounded follow-up context", () => {
    const older = {
      name: "db-old",
      resource_type: "postgresql-server",
      evidence_ref: "inventory:/subscriptions/test/resourceGroups/rg/providers/db/old",
    };
    const current = {
      name: "db-current",
      resource_type: "postgresql-server",
      evidence_ref: "inventory:/subscriptions/test/resourceGroups/rg/providers/db/current",
    };

    const payload = createBackendRequestPayload("언제부터 중지되어 있었어?", liveSnap(), [
      { role: "assistant", content: "old", resourceContext: older },
      { role: "user", content: "중지된 DB 있어?" },
      { role: "assistant", content: "current", resourceContext: current },
    ], "session-42");

    expect(payload.resource_context).toEqual(current);
    expect(payload.history).toEqual([
      { role: "assistant", content: "old" },
      { role: "user", content: "중지된 DB 있어?" },
      { role: "assistant", content: "current" },
    ]);
  });

  test("does not reuse resource context across a later unrelated assistant turn", () => {
    const payload = createBackendRequestPayload("언제부터였어?", liveSnap(), [
      {
        role: "assistant",
        content: "db result",
        resourceContext: {
          name: "db-old",
          resource_type: "postgresql-server",
          evidence_ref: "inventory:/subscriptions/test/resourceGroups/rg/providers/db/old",
        },
      },
      { role: "user", content: "다른 질문" },
      { role: "assistant", content: "unrelated answer" },
    ], "session-42");

    expect(payload.resource_context).toBeUndefined();
  });

  test("binds a follow-up to the latest assistant semantic request", () => {
    const olderRequestId = crypto.randomUUID();
    const latestRequestId = crypto.randomUUID();
    const payload = createBackendRequestPayload("Create a document.", null, [
      {
        role: "assistant",
        content: "older",
        semanticRequestId: olderRequestId,
        semanticDisposition: "answered",
      },
      { role: "user", content: "new question" },
      {
        role: "assistant",
        content: "verified result",
        semanticRequestId: latestRequestId,
        semanticDisposition: "answered",
      },
    ], "session-1");

    expect(payload.source_request_id).toBe(latestRequestId);
    expect(payload.history).toEqual([
      { role: "assistant", content: "older" },
      { role: "user", content: "new question" },
      { role: "assistant", content: "verified result" },
    ]);
  });

  test("keeps the latest answered source after a document draft", () => {
    const answeredRequestId = crypto.randomUUID();
    const draftRequestId = crypto.randomUUID();
    const payload = createBackendRequestPayload("Create another document.", null, [
      {
        role: "assistant",
        content: "verified result",
        semanticRequestId: answeredRequestId,
        semanticDisposition: "answered",
      },
      {
        role: "assistant",
        content: "document draft",
        semanticRequestId: draftRequestId,
        semanticDisposition: "action_draft",
      },
    ], "session-1");

    expect(payload.source_request_id).toBe(answeredRequestId);
  });
});

describe("snapshotCitations", () => {
  test("includes bounded representative record values", () => {
    const citations = snapshotCitations({
      ...liveSnap(),
      records: {
        direct_relationships: [{
          direction: "incoming",
          link_type: "contains",
          source: "example-resource-group",
          target: "kubernetes-cluster",
          nested: { hidden: true },
        }],
      },
    });

    expect(citations.at(-1)).toEqual({
      label: "records.direct_relationships",
      value: "1 row(s) - direction: incoming; link type: contains; source: example-resource-group; target: kubernetes-cluster",
    });
    expect(citations.at(-1)?.value).not.toContain("nested");
  });

  test("does not present screen context as evidence for an unverified server hold", () => {
    expect(citationsForVerification(liveSnap(), {
      status: "unverified",
      authority: "unavailable",
      checks_completed: 0,
      checks_total: 0,
      evidence_refs: [],
      reason_code: "semantic_evidence_held",
    })).toEqual([]);
  });

  test("uses screen context only when no server verification result exists", () => {
    expect(citationsForVerification(liveSnap(), undefined)).toEqual(snapshotCitations(liveSnap()));
  });

  test("preserves goal evidence_refs and grounded code_artifacts on advisory responses", () => {
    const pureGeneral = citationsForAdvisoryResponse({
      answer: "General explanation.",
      goals: [
        {
          goal_id: "general-knowledge",
          kind: "knowledge",
          status: "answered",
          required: true,
          evidence_refs: [],
          limitation: null,
        },
      ],
      role_agent: "Bragi",
      quality_status: "limited",
      refinements: 0,
      execution_authority: false,
    });
    expect(pureGeneral).toEqual([]);

    const groundedAdvisory = citationsForAdvisoryResponse(
      {
        answer: "FDAI Console Web is a zero-secret read-only SPA.",
        goals: [
          {
            goal_id: "security-posture",
            kind: "knowledge",
            status: "answered",
            required: true,
            evidence_refs: [],
            limitation: null,
          },
          {
            goal_id: "live-example",
            kind: "environment_example",
            status: "answered",
            required: false,
            evidence_refs: ["code_security:fdai:latest"],
            limitation: null,
          },
        ],
        role_agent: "Bragi",
        quality_status: "passed",
        refinements: 0,
        execution_authority: false,
      },
      [
        {
          artifact_ref: `code:sha256:${"a".repeat(64)}`,
          language: "markdown",
          content: "# Console Web Security Boundary",
          sha256: "a".repeat(64),
          validation_status: "valid",
          validation_detail:
            "architecture.console-web-security-posture (.github/instructions/app-shape.instructions.md:1-60#Layer Boundaries (security))",
        },
      ],
    );
    expect(groundedAdvisory).toEqual([
      { label: "evidence.1", value: "code_security:fdai:latest" },
      {
        label: "behavior.1",
        value:
          "architecture.console-web-security-posture (.github/instructions/app-shape.instructions.md:1-60#Layer Boundaries (security))",
      },
    ]);
  });
});

describe("backend health probing", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    setChatAuth(null);
  });

  test("deduplicates concurrent and repeated probes", async () => {
    const fetchMock = vi.fn(
      async (_url: string, _init?: RequestInit) =>
        new Response(
          JSON.stringify({ available: true, mode: "test", model: "m", endpoint: null }),
          { status: 200, headers: { "content-type": "application/json" } },
        ),
    );
    vi.stubGlobal("fetch", fetchMock);
    const probeBackend = createBackendHealthProbe(healthUrl, () => requestHeaders(), parseRouter);

    const [first, second] = await Promise.all([probeBackend(), probeBackend()]);
    const cached = await probeBackend();

    expect(first.available).toBe(true);
    expect(second).toEqual(first);
    expect(cached).toEqual(first);
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });

  test("attaches the current bearer token", async () => {
    const fetchMock = vi.fn(
      async (_url: string, _init?: RequestInit) =>
        new Response(
          JSON.stringify({ available: true, mode: "test", model: "m", endpoint: null }),
          { status: 200, headers: { "content-type": "application/json" } },
        ),
    );
    vi.stubGlobal("fetch", fetchMock);
    setChatAuth({
      devMode: false,
      account: null,
      getAuthorizationHeader: async () => "Bearer test-token",
      signIn: async () => undefined,
      signOut: async () => undefined,
    });
    const probeBackend = createBackendHealthProbe(healthUrl, () => requestHeaders(), parseRouter);

    await probeBackend();

    const init = fetchMock.mock.calls[0]?.[1] as RequestInit;
    expect((init.headers as Record<string, string>).authorization).toBe("Bearer test-token");
  });
});
