// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { afterEach, describe, expect, test, vi } from "vitest";
import {
  clearScheduledTimeouts,
  matchingTurnIndexes,
  clampDockWidth,
  parseDeckLayoutMode,
  provisionalReplyAgent,
  replyAgent,
  replyAgentLabel,
  restoredTurn,
  sessionIdFor,
} from "./command-deck";
import { regenerationSubmission } from "./use-command-deck-composer";
import { requestSnapshotForSubmit } from "./use-command-deck-submit";
import { sessionStore } from "./use-command-deck-sessions";
import {
  handoverGoalIdForSessionKey,
  routePromptToAgent,
} from "./command-deck-session";

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("Agent conversation routing", () => {
  test("addresses every turn in an agent-bound conversation", () => {
    expect(routePromptToAgent("What changed?", "Muninn")).toBe("@Muninn What changed?");
    expect(routePromptToAgent("What changed?", undefined)).toBe("What changed?");
  });

  test("extracts a handover goal only from its bounded session namespace", () => {
    const goalId = "a".repeat(64);
    expect(handoverGoalIdForSessionKey(`user:scope:handover:${goalId}`)).toBe(goalId);
    expect(handoverGoalIdForSessionKey("user:scope:agent:Muninn")).toBeUndefined();
  });
});

describe("Deck scheduled work", () => {
  test("cancels every tracked context timeout", () => {
    const timers = new Set([11, 12, 13]);
    const cleared: number[] = [];

    clearScheduledTimeouts(timers, (timer) => cleared.push(timer));

    expect(cleared).toEqual([11, 12, 13]);
    expect(timers.size).toBe(0);
  });
});

describe("Deck regeneration", () => {
  test("replays an unscoped question without inheriting a later screen attachment", () => {
    const replay = regenerationSubmission([
      { id: "q", role: "operator", text: "Explain SLOs", at: "10:00:00" },
      { id: "a", role: "deck", text: "An SLO is a target.", at: "10:00:01" },
    ], 1);
    expect(replay?.options.snapshot).toBeNull();
  });
  test("freezes the view snapshot before route refresh can mutate it", () => {
    const source = {
      routeId: "agent-activity",
      routeLabel: "Agent activity",
      headline: "Incident activity",
      capturedAt: "2026-08-14T00:00:00Z",
      facts: [{ key: "incidents", value: 1 }],
      records: { incidents: [{ count: 1 }] },
    };

    const frozen = requestSnapshotForSubmit(source, undefined);
    source.facts[0]!.value = 2;
    source.records.incidents[0]!.count = 2;

    expect(frozen).not.toBe(source);
    expect(frozen?.facts[0]?.value).toBe(1);
    expect(frozen?.records?.incidents?.[0]).toEqual({ count: 1 });
  });

  test("replays the question with only preceding history and the verified binding", () => {
    const binding = {
      kind: "incident" as const,
      incidentId: "incident-1",
      correlationId: "correlation-1",
    };
    const requestSnapshot = {
      routeId: "agent-activity",
      routeLabel: "Agent activity",
      headline: "Incident activity",
      capturedAt: "2026-08-14T00:00:00Z",
      facts: [],
    };
    const turns = [
      { id: "context", role: "deck" as const, text: "Bound incident", at: "10:00:00" },
      {
        id: "question",
        role: "operator" as const,
        text: "Investigate it",
        at: "10:00:01",
        requestSnapshot,
      },
      {
        id: "answer",
        role: "deck" as const,
        text: "Verified incident evidence",
        at: "10:00:02",
        conversationBinding: binding,
        semanticReceipt: {
          schema_version: "1.0.0" as const,
          projection_id: "00000000-0000-0000-0000-000000000000",
          request_id: "00000000-0000-0000-0000-000000000000",
          disposition: "answered" as const,
          reason_code: "query_completed",
          semantic_route: "verified_query_plan" as const,
          execution_authority: false as const,
        },
      },
    ];

    expect(regenerationSubmission(turns, 2)).toEqual({
      text: "Investigate it",
      options: {
        historyTurns: [turns[0]],
        conversationBinding: binding,
        requestId: "00000000-0000-0000-0000-000000000000",
        snapshot: requestSnapshot,
      },
    });
  });
});

describe("Deck layout mode", () => {
  test("restores supported modes and defaults malformed values to the right dock", () => {
    expect(parseDeckLayoutMode("floating")).toBe("floating");
    expect(parseDeckLayoutMode("dock")).toBe("dock");
    expect(parseDeckLayoutMode("workspace")).toBe("workspace");
    expect(parseDeckLayoutMode("unknown")).toBe("dock");
    expect(parseDeckLayoutMode(null)).toBe("dock");
  });

  test("clamps right-sidebar width to a usable viewport range", () => {
    expect(clampDockWidth(100, 1440)).toBe(340);
    expect(clampDockWidth(500, 1440)).toBe(500);
    expect(clampDockWidth(900, 1440)).toBe(720);
    expect(clampDockWidth(600, 800)).toBe(480);
  });
});

describe("Deck backend session IDs", () => {
  test("isolates transcripts and restores an existing session ID", () => {
    const sessions = new Map<string, string>();
    let next = 0;
    const create = () => `session-${++next}`;

    const general = sessionIdFor(sessions, "screen", create);
    const forseti = sessionIdFor(sessions, "agent:Forseti", create);

    expect(general).not.toBe(forseti);
    expect(sessionIdFor(sessions, "screen", create)).toBe(general);
    expect(next).toBe(2);
  });

  test("reconstructs the same server ID after browser state is recreated", () => {
    const sessionKey = "screen:abc12345:/overview";

    expect(sessionIdFor(new Map(), sessionKey)).toBe(sessionKey);
    expect(sessionIdFor(new Map(), sessionKey)).toBe(sessionKey);
  });

  test("bounds long route keys without losing deterministic identity", () => {
    const firstKey = `screen:abc12345:/${"a".repeat(240)}`;
    const secondKey = `screen:abc12345:/${"a".repeat(239)}b`;

    const first = sessionIdFor(new Map(), firstKey);
    expect(first).toHaveLength(200);
    expect(sessionIdFor(new Map(), firstKey)).toBe(first);
    expect(sessionIdFor(new Map(), secondKey)).not.toBe(first);
  });
});

describe("Deck browser persistence", () => {
  test("uses persistent local storage for the conversation cache", () => {
    const localStorage = {} as Storage;
    vi.stubGlobal("window", {
      localStorage,
      sessionStorage: {} as Storage,
    });

    expect(sessionStore()).toBe(localStorage);
  });
});

describe("Deck transcript search", () => {
  test("matches case-insensitively and ignores a blank query", () => {
    const turns = [
      { text: "Explain the current HIL decision" },
      { text: "No matching content" },
      { text: "HIL is waiting for Var" },
    ];

    expect(matchingTurnIndexes(turns, " hil ")).toEqual([0, 2]);
    expect(matchingTurnIndexes(turns, "   ")).toEqual([]);
  });
});

describe("terminal reply attribution", () => {
  test("keeps the selected agent visible while its reply is streaming", () => {
    expect(provisionalReplyAgent("Heimdall")).toBe("Heimdall");
    expect(provisionalReplyAgent(undefined)).toBe("Bragi");
  });

  test("keeps the delegated specialist as the reply owner", () => {
    const delegation = { primary_agent: "Saga", contributors: [] };
    const verification = {
      authority: "client_snapshot",
      checks_completed: 0,
      checks_total: 1,
      evidence_refs: [],
      reason_code: "screen_claim_mismatch",
    } as const;

    expect(replyAgent({ delegation, verification: { ...verification, status: "unverified" } }))
      .toBe("Saga");
    expect(replyAgent({ delegation, verification: { ...verification, status: "corrected" } }))
      .toBe("Saga");
    expect(replyAgent({ delegation, verification: { ...verification, status: "consistent" } }))
      .toBe("Saga");
    expect(replyAgent({ verification: { ...verification, status: "consistent" } }))
      .toBe("Bragi");
  });

  test("shows the selected specialist when a turn is handed back to Bragi", () => {
    expect(replyAgentLabel("Bragi", {
      primary_agent: "Bragi",
      contributors: [],
      handoff_from: "Heimdall",
      handoff_reason: "insufficient_agent_evidence",
    })).toBe("Heimdall -> Bragi");
    expect(replyAgentLabel("Heimdall", {
      primary_agent: "Heimdall",
      contributors: [],
    })).toBe("Heimdall");
  });
});

describe("durable transcript restoration", () => {
  test("maps principal-scoped operator and assistant records into deck turns", () => {
    const operator = restoredTurn({
      turn_id: "turn-1",
      conversation_id: "conversation-1",
      turn_index: 0,
      role: "operator",
      content: "Show major issues.",
      recorded_at: "2026-07-16T07:00:00Z",
      metadata: {
        attachments: JSON.stringify([{
          id: "att-image-1",
          name: "screenshot.png",
          media_type: "image/png",
        }]),
      },
    });
    const assistant = restoredTurn({
      turn_id: "turn-2",
      conversation_id: "conversation-1",
      turn_index: 1,
      role: "assistant",
      content: "No high issues.",
      recorded_at: "2026-07-16T07:00:01Z",
      metadata: { source: "llm:test", agent: "Bragi" },
    });

    expect(operator).toMatchObject({ id: "turn-1", role: "operator", text: "Show major issues." });
    expect(assistant).toMatchObject({
      id: "turn-2",
      role: "deck",
      text: "No high issues.",
      source: "llm:test",
      agent: "Bragi",
      terminal: true,
    });
    expect(operator.recordedAt).toBe("2026-07-16T07:00:00Z");
    expect(operator.attachments).toEqual([{
      id: "att-image-1",
      name: "screenshot.png",
      mediaType: "image/png",
      conversationId: "conversation-1",
    }]);
  });

  test("restores the recorded token usage and model latency of a historical turn", () => {
    const assistant = restoredTurn({
      turn_id: "turn-3",
      conversation_id: "conversation-1",
      turn_index: 1,
      role: "assistant",
      content: "Verified.",
      recorded_at: "2026-07-16T07:00:03Z",
      metadata: {
        replay_payload: JSON.stringify({
          answer: "Verified.",
          model: "test-model",
          latency_ms: 18123.4,
          usage: {
            model_calls: 8,
            prompt_tokens: 28555,
            completion_tokens: 1328,
            total_tokens: 29883,
            cached_tokens: 20480,
          },
        }),
      },
    });

    expect(assistant.modelUsage).toEqual({
      model_calls: 8,
      prompt_tokens: 28555,
      completion_tokens: 1328,
      total_tokens: 29883,
      cached_tokens: 20480,
    });
    expect(assistant.modelLatencyMs).toBe(18123);
  });

  test("restores bounded terminal replay metadata for historical trajectories", () => {
    const presentationRef = "inventory:snapshot";
    const assistant = restoredTurn({
      turn_id: "turn-2",
      conversation_id: "conversation-1",
      turn_index: 1,
      role: "assistant",
      content: "One service is unavailable.",
      recorded_at: "2026-07-16T07:00:03Z",
      metadata: {
        replay_payload: JSON.stringify({
          answer: "One service is unavailable.",
          model: "test-model",
          latency_ms: 3000,
          answer_plan: {
            intent: "status",
            detail_level: "standard",
            format: "prose",
            sections: ["Summary"],
            evidence_requirement: "server_read_model",
            max_words: 300,
            discuss: "skip",
            explicit_overrides: [],
            preference_applied: false,
          },
          delegation: { primary_agent: "Bragi", contributors: ["Heimdall"] },
          verification: {
            status: "consistent",
            authority: "server_evidence",
            checks_completed: 1,
            checks_total: 1,
            evidence_refs: ["inventory:snapshot"],
            reason_code: null,
          },
          presentation_artifact: {
            schema_version: 1,
            layout: "stack",
            evidence_refs: [presentationRef],
            blocks: [{
              slot_id: "overview",
              kind: "summary",
              title: "Inventory",
              emphasis: "primary",
              collapsed: false,
              evidence_refs: [presentationRef],
              data: { items: [{ label: "Resources", value: "2", tone: "neutral" }] },
            }],
          },
          resource_context: {
            name: "example-service",
            resource_type: "compute.service",
            evidence_ref: "inventory:snapshot",
          },
          model_trace: {
            schema_version: 1,
            redacted: true,
            omitted_calls: 0,
            calls: [{
              call_id: "model-call-1",
              kind: "answer-stream",
              model: "test-model",
              status: "completed",
              started_at: "2026-07-16T07:00:00Z",
              completed_at: "2026-07-16T07:00:03Z",
              duration_ms: 3000,
              request: {
                messages: [{ role: "user", content: "question" }],
                sha256: "a".repeat(64),
              },
              response: {
                role: "assistant",
                content: "One service is unavailable.",
                sha256: "b".repeat(64),
              },
              usage: { total_tokens: 12 },
              redactions: [],
            }],
          },
          turn_timing: {
            schema_version: 1,
            started_at: "2026-07-16T07:00:00Z",
            completed_at: "2026-07-16T07:00:03Z",
            duration_ms: 3000,
            phases: [{
              phase: "generation",
              status: "completed",
              started_at: "2026-07-16T07:00:00Z",
              completed_at: "2026-07-16T07:00:03Z",
              duration_ms: 3000,
            }],
          },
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
              recorded_at: "2026-07-16T07:00:02Z",
            }],
            omitted: { activities: 0, branches: 0, milestones: 0 },
            truncated_outputs: 0,
          },
          semantic_receipt: {
            schema_version: "1.0.0",
            projection_id: `00000000-0000-4000-8000-${"0".repeat(12)}`,
            request_id: `00000000-0000-4000-8000-${"0".repeat(11)}1`,
            disposition: "answered",
            reason_code: "query_completed",
            semantic_route: "verified_query_plan",
            ontology_release_digest: `sha256:${"a".repeat(64)}`,
            principal_manifest_digest: `sha256:${"b".repeat(64)}`,
            plan_digest: `sha256:${"c".repeat(64)}`,
            execution_receipt_digest: `sha256:${"d".repeat(64)}`,
            execution_authority: false,
          },
          assessment_id: `conversation-assessment:${"e".repeat(64)}`,
        }),
      },
    });

    expect(assistant).toMatchObject({
      recordedAt: "2026-07-16T07:00:03Z",
      source: "llm:test-model / 3000ms",
      assessmentId: `conversation-assessment:${"e".repeat(64)}`,
      agent: "Bragi",
      answerPlan: { intent: "status", format: "prose" },
      delegation: { primary_agent: "Bragi", contributors: ["Heimdall"] },
      verification: { status: "consistent", evidence_refs: ["inventory:snapshot"] },
      resourceContext: { name: "example-service" },
      modelTrace: { calls: [{ kind: "answer-stream", duration_ms: 3000 }] },
      turnTiming: { phases: [{ phase: "generation", duration_ms: 3000 }] },
      trajectoryDetail: {
        activities: [{ execution: { output: '{"count":2}' } }],
        milestones: [{ text: "Inventory complete" }],
      },
      presentationArtifact: { blocks: [{ slotId: "overview" }] },
      semanticReceipt: {
        projection_id: `00000000-0000-4000-8000-${"0".repeat(12)}`,
        request_id: `00000000-0000-4000-8000-${"0".repeat(11)}1`,
        execution_authority: false,
      },
    });
  });

  test("ignores malformed or mismatched durable replay metadata", () => {
    const base = {
      turn_id: "turn-2",
      conversation_id: "conversation-1",
      turn_index: 1,
      role: "assistant" as const,
      content: "Canonical answer",
      recorded_at: "2026-07-16T07:00:03Z",
    };

    expect(restoredTurn({ ...base, metadata: { replay_payload: "not-json" } }).answerPlan)
      .toBeUndefined();
    expect(restoredTurn({
      ...base,
      metadata: { replay_payload: JSON.stringify({ answer: "Different answer", answer_plan: {} }) },
    }).answerPlan).toBeUndefined();
  });
});
