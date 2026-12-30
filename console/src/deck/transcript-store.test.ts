// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import {
  parseTurns,
  serializePersistedTurnsWithinLimit,
  serializeTurns,
  MAX_TRANSCRIPT_JSON_CHARS,
  MAX_TRANSCRIPT_TURNS,
  transcriptKeyFor,
  TRANSCRIPT_KEY,
  type PersistedTurn,
} from "./transcript-store";

describe("transcriptKeyFor", () => {
  it("keeps the general session on the base key (back-compat)", () => {
    expect(transcriptKeyFor("screen")).toBe(TRANSCRIPT_KEY);
  });

  it("gives each non-general session its own namespaced key", () => {
    expect(transcriptKeyFor("agent:Forseti")).toBe(`${TRANSCRIPT_KEY}::agent:Forseti`);
    expect(transcriptKeyFor("agent:Forseti")).not.toBe(transcriptKeyFor("agent:Odin"));
  });
});

describe("serializeTurns", () => {
  it("bounds oversized transcript serialization logarithmically", () => {
    const turns: PersistedTurn[] = Array.from({ length: MAX_TRANSCRIPT_TURNS }, (_, index) => ({
      id: `turn-${index}`,
      role: "deck",
      text: "x".repeat(200_000),
      at: "10:00:00",
      terminal: true,
    }));
    let stringifyCalls = 0;

    const serialized = serializePersistedTurnsWithinLimit(turns, (value) => {
      stringifyCalls += 1;
      return JSON.stringify(value);
    });

    expect(serialized.length).toBeLessThanOrEqual(MAX_TRANSCRIPT_JSON_CHARS);
    expect(parseTurns(serialized).length).toBeGreaterThan(0);
    expect(stringifyCalls).toBeLessThanOrEqual(8);
  });

  it("round-trips an exact no-authority semantic receipt", () => {
    const semanticReceipt = {
      schema_version: "1.0.0" as const,
      projection_id: `00000000-0000-4000-8000-${"0".repeat(12)}`,
      request_id: `00000000-0000-4000-8000-${"0".repeat(11)}1`,
      disposition: "answered" as const,
      reason_code: "query_completed",
      semantic_route: "verified_query_plan" as const,
      ontology_release_digest: `sha256:${"a".repeat(64)}`,
      principal_manifest_digest: `sha256:${"b".repeat(64)}`,
      plan_digest: `sha256:${"c".repeat(64)}`,
      execution_receipt_digest: `sha256:${"d".repeat(64)}`,
      execution_authority: false as const,
    };

    const parsed = parseTurns(serializeTurns([{
      id: "turn-semantic-receipt",
      assessmentId: `conversation-assessment:${"e".repeat(64)}`,
      role: "deck",
      text: "Grounded answer",
      at: "10:00:00",
      terminal: true,
      semanticReceipt,
    }]));

    expect(parsed[0]?.semanticReceipt).toEqual(semanticReceipt);
    expect(parsed[0]?.assessmentId).toBe(`conversation-assessment:${"e".repeat(64)}`);
  });

  it("round-trips verified and unverified mixed presentations", () => {
    const evidenceRef = "subscription-health:test@2026-08-05T00:00:00Z";
    for (const status of ["verified", "unverified"] as const) {
      const serialized = serializeTurns([{
        id: `turn-presentation-${status}`,
        role: "deck",
        text: "Canonical fallback",
        at: "10:00:00",
        terminal: true,
        verification: {
          status,
          authority: "server_subscription_health",
          checks_completed: status === "verified" ? 1 : 0,
          checks_total: 1,
          evidence_refs: [evidenceRef],
          reason_code: status === "verified"
            ? "subscription_health_grounded"
            : "subscription_health_partial",
        },
        presentationArtifact: {
          schemaVersion: 1,
          layout: "stack",
          evidenceRefs: [evidenceRef],
          blocks: [{
            slotId: "overview",
            kind: "summary",
            title: "Azure scope health",
            emphasis: "primary",
            collapsed: false,
            evidenceRefs: [evidenceRef],
            data: { items: [{ label: "Resources checked", value: "454", tone: "neutral" }] },
          }],
        },
      }]);

      expect(parseTurns(serialized)[0]?.presentationArtifact?.blocks[0]?.slotId)
        .toBe("overview");
    }
  });

  it("round-trips the verified incident binding for regenerated turns", () => {
    const serialized = serializeTurns([{
      id: "turn-incident-binding",
      role: "deck",
      text: "Verified incident evidence",
      at: "10:00:00",
      terminal: true,
      conversationBinding: {
        kind: "incident",
        incidentId: "incident-1",
        correlationId: "correlation-1",
      },
    }]);

    expect(parseTurns(serialized)[0]?.conversationBinding).toEqual({
      kind: "incident",
      incidentId: "incident-1",
      correlationId: "correlation-1",
    });
  });

  it("persists image descriptors without persisting inline image bytes", () => {
    const serialized = serializeTurns([{
      id: "turn-image",
      role: "operator",
      text: "What is shown?",
      at: "10:00:00",
      attachments: [{
        id: "att-image-1",
        name: "screenshot.png",
        mediaType: "image/png",
        conversationId: "conversation-1",
        src: "data:image/png;base64,secret-image-bytes",
      }],
    }]);

    expect(serialized).not.toContain("secret-image-bytes");
    expect(parseTurns(serialized)[0]?.attachments).toEqual([{
      id: "att-image-1",
      name: "screenshot.png",
      mediaType: "image/png",
      conversationId: "conversation-1",
    }]);
  });

  it("round-trips completed turns", () => {
    const turns = [
      {
        id: "1",
        role: "operator" as const,
        text: "what is the tier mix?",
        at: "10:00:00",
        recordedAt: "2026-07-31T01:00:00Z",
      },
      {
        id: "2",
        role: "deck" as const,
        text: "T0 78%",
        at: "10:00:01",
        recordedAt: "2026-07-31T01:00:01Z",
        source: "llm:x",
        modelLatencyMs: 8450,
        modelUsage: {
          prompt_tokens: 1600,
          completion_tokens: 142,
          total_tokens: 1742,
        },
        modelTrace: {
          schema_version: 1 as const,
          redacted: true as const,
          omitted_calls: 0,
          calls: [{
            call_id: "model-call-1",
            kind: "answer-stream",
            model: "test-model",
            status: "completed" as const,
            started_at: "2026-07-31T01:00:00Z",
            completed_at: "2026-07-31T01:00:01Z",
            duration_ms: 1000,
            request: {
              messages: [{ role: "user" as const, content: "question" }],
              sha256: "a".repeat(64),
            },
            response: {
              role: "assistant" as const,
              content: "answer",
              sha256: "b".repeat(64),
            },
            usage: { total_tokens: 12 },
            redactions: [],
          }],
        },
        pantheonPromptProfiles: {
          answer_participants: [{
            agent: "Heimdall",
            prompt_version: "1",
            system_text_sha256: "c".repeat(64),
            situation: "operator:direct:T0:en",
          }],
          evaluator_profiles: [],
        },
        turnTiming: {
          schema_version: 1 as const,
          started_at: "2026-07-31T01:00:00Z",
          completed_at: "2026-07-31T01:00:01Z",
          duration_ms: 1000,
          phases: [{
            phase: "generation" as const,
            status: "completed" as const,
            started_at: "2026-07-31T01:00:00Z",
            completed_at: "2026-07-31T01:00:01Z",
            duration_ms: 1000,
          }],
        },
        trajectoryDetail: {
          schema_version: 1 as const,
          activities: [{
            activityId: "query-1",
            kind: "query",
            status: "completed" as const,
            label: "Query inventory",
            completed: 1,
            total: 1,
            execution: {
              tool: "inventory",
              command: '{"query":"status"}',
              inputKind: "query" as const,
              redacted: true as const,
              output: '{"count":2}',
            },
          }],
          branches: [],
          milestones: [{
            messageId: "milestone-1",
            text: "Inventory complete",
            recordedAt: "2026-07-31T01:00:00Z",
          }],
          omitted: { activities: 0, branches: 0, milestones: 0 },
          truncated_outputs: 0,
        },
        citations: [{ label: "tier", value: "T0" }],
        followUps: ["Show T1"],
        terminal: true,
        revision: 1,
        resourceContext: {
          name: "db-current",
          resource_type: "postgresql-server",
          evidence_ref: "inventory:/subscriptions/test/resourceGroups/rg/providers/db/current",
        },
        documentArtifact: {
          sourceRequestId: `00000000-0000-4000-8000-${"0".repeat(11)}1`,
          previewMarkdown: "# FDAI conversation evidence report",
          expectedRows: 24,
          includedRows: 24,
          complete: true as const,
          sha256: "a".repeat(64),
          markdownUrl: `/chat/documents/00000000-0000-4000-8000-${"0".repeat(11)}1/markdown`,
          pdfUrl: `/chat/documents/00000000-0000-4000-8000-${"0".repeat(11)}1/pdf`,
        },
        answerPlanning: {
          mode: "shadow" as const,
          status: "completed" as const,
          primary_agent: "Forseti",
          consulted_agents: ["Freyr", "Njord"],
          contributions: [
            {
              agent: "Freyr",
              evidence_refs: ["agent-owned:freyr:1"],
              confidence: 0.8,
              suggested_sections: ["trade_offs"],
            },
          ],
          failures: [],
          elapsed_ms: 12,
          unique_evidence_count: 1,
          duplicate_evidence_count: 0,
          conflicting_evidence_refs: [],
          covered_sections: ["trade_offs"],
          estimated_added_tokens: 24,
          budget: {
            max_contributors: 2,
            max_rounds: 1,
            max_wall_ms: 1200,
            max_added_tokens: 800,
            nested_rounds: false as const,
          },
          reason: null,
        },
        intentGraph: {
          schema_version: 2 as const,
          goals: [{
            goal_id: "health",
            intent: "status",
            capability: "query_subscription_health",
            arguments: { lookback_seconds: 3600 },
            depends_on: [],
            evidence_mode: "operational",
            freshness_required: true,
            confidence: 0.9,
            alternatives: [],
          }],
          clarification: null,
          confidence: 0.9,
          action_posture: "advise_only" as const,
        },
        intentGraphEvidence: {
          schema_version: 2 as const,
          status: "partial" as const,
          evidence_mode: "partial" as const,
          goals: [{
            goal_id: "health",
            intent: "status",
            capability: "query_subscription_health",
            evidence_mode: "operational",
            status: "completed" as const,
            duration_ms: 12,
            depends_on: [],
            task_id: "request-1:health",
            started_at: "2026-08-02T03:00:00Z",
            completed_at: "2026-08-02T03:00:00.012Z",
          }],
        },
        evidenceMode: "partial" as const,
        delegation: {
          primary_agent: "Heimdall",
          contributors: ["Forseti"],
          trace_ref: "trace-agent-grounding",
        },
        verification: {
          status: "corrected" as const,
          authority: "server_read_model",
          checks_completed: 1,
          checks_total: 1,
          evidence_refs: ["incident:corr-1"],
          reason_code: "grounded_rca",
          claims: [{
            claim_id: "c001",
            kind: "id" as const,
            text: "corr-1",
            span: { start: 0, end: 6 },
            raw_value: "corr-1",
            normalized_value: "corr-1",
            unit: null,
            anchors: ["correlation"],
            status: "supported" as const,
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
            }],
          },
        },
      },
      {
        id: "3",
        role: "deck" as const,
        text: "Context for Forseti",
        groundingText: "Context for a conversation about the FDAI agent Forseti.",
        at: "10:00:02",
        source: "context",
        agent: "Forseti",
      },
    ];
    const parsed = parseTurns(serializeTurns(turns));
    expect(parsed).toHaveLength(3);
    expect(parsed[0]!.text).toBe("what is the tier mix?");
    expect(parsed[1]!.source).toBe("llm:x");
    expect(parsed[1]!.modelTrace?.calls[0]?.response?.content).toBe("answer");
    expect(parsed[1]!.pantheonPromptProfiles?.answer_participants[0]?.agent)
      .toBe("Heimdall");
    expect(parsed[1]!.modelLatencyMs).toBe(8450);
    expect(parsed[1]!.modelUsage?.total_tokens).toBe(1742);
    expect(parsed[1]!.turnTiming?.phases[0]?.phase).toBe("generation");
    expect(parsed[1]!.trajectoryDetail?.activities[0]?.execution?.output).toBe('{"count":2}');
    expect(parsed[1]!.citations).toEqual([{ label: "tier", value: "T0" }]);
    expect(parsed[1]!.followUps).toEqual(["Show T1"]);
    expect(parsed[1]!.terminal).toBe(true);
    expect(parsed[1]!.revision).toBe(1);
    expect(parsed[0]!.recordedAt).toBe("2026-07-31T01:00:00Z");
    expect(parsed[1]!.recordedAt).toBe("2026-07-31T01:00:01Z");
    expect(parsed[1]!.resourceContext?.name).toBe("db-current");
    expect(parsed[1]!.documentArtifact?.includedRows).toBe(24);
    expect(parsed[1]!.answerPlanning?.consulted_agents).toEqual(["Freyr", "Njord"]);
    expect(parsed[1]!.intentGraph?.goals[0]?.goal_id).toBe("health");
    expect(parsed[1]!.intentGraphEvidence?.status).toBe("partial");
    expect(parsed[1]!.evidenceMode).toBe("partial");
    expect(parsed[1]!.delegation).toEqual({
      primary_agent: "Heimdall",
      contributors: ["Forseti"],
      trace_ref: "trace-agent-grounding",
    });
    expect(parsed[1]!.verification?.status).toBe("corrected");
    expect(parsed[1]!.verification?.claims?.[0]?.claim_id).toBe("c001");
    expect(parsed[1]!.verification?.evidence_manifest?.manifest_id).toBe("sha256:abc");
    expect(parsed[2]!.agent).toBe("Forseti"); // agent identity survives reload
    expect(parsed[2]!.groundingText).toContain("FDAI agent Forseti");
  });

  it("drops a still-streaming turn", () => {
    const turns = [
      { id: "1", role: "operator" as const, text: "hi", at: "10:00:00" },
      { id: "2", role: "deck" as const, text: "partial", at: "10:00:01", streaming: true },
    ];
    const parsed = parseTurns(serializeTurns(turns));
    expect(parsed).toHaveLength(1);
    expect(parsed[0]!.id).toBe("1");
  });

  it("round-trips a completed investigation timeline", () => {
    const turns = [{
      id: "activity-1",
      role: "deck" as const,
      kind: "activity" as const,
      text: "Resolve scope\nCheck health",
      at: "10:00:00",
      terminal: true,
      branches: [
        {
          branchId: "request-1:tool",
          kind: "tool" as const,
          parentBranchId: null,
          status: "completed" as const,
          summary: "tool evidence ready",
          startedAt: "2026-07-27T01:00:00Z",
          completedAt: "2026-07-27T01:00:01Z",
          durationMs: 1000,
          evidenceRefs: ["tool:result:1"],
        },
      ],
      activities: [
        {
          activityId: "scope",
          kind: "scope.resolved",
          status: "completed" as const,
          label: "Resolve scope",
          completed: 1,
          total: 1,
          execution: {
            tool: "FDAI inventory",
            command: '{"query":{"source":"current"}}',
            inputKind: "query" as const,
            target: {
              interfaceKind: "internal_query" as const,
              service: "core-control-plane",
              component: "OntologyQueryPlanExecutor",
              operation: "object_set_materialization",
              sourceKind: "ontology_instance_store",
              transport: "event_bus" as const,
            },
            redacted: true as const,
            output: "{\"status\": \"available\"}",
            durationMs: 250,
          },
        },
      ],
    }];

    const parsed = parseTurns(serializeTurns(turns));

    expect(parsed[0]?.kind).toBe("activity");
    expect(parsed[0]?.branches?.[0]?.status).toBe("completed");
    expect(parsed[0]?.activities?.[0]?.activityId).toBe("scope");
    expect(parsed[0]?.activities?.[0]?.execution?.command).toContain('"source":"current"');
    expect(parsed[0]?.activities?.[0]?.execution?.inputKind).toBe("query");
    expect(parsed[0]?.activities?.[0]?.execution?.target?.operation)
      .toBe("object_set_materialization");
    expect(parsed[0]?.activities?.[0]?.execution?.output).toContain("available");
  });

  it("keeps a stopped investigation's plan pin and stop marker", () => {
    const stopped = {
      id: "activity-stopped",
      role: "deck" as const,
      kind: "activity" as const,
      text: "Check health",
      at: "10:00:00",
      terminal: true,
      stopped: true,
      workProgressShape: { schema_version: 1 as const, density: "procedural" as const, waves: 2, planned_reads: 3 },
      activities: [{
        activityId: "health",
        kind: "ontology_query",
        status: "running" as const,
        label: "Check health",
        completed: 0,
        total: 1,
      }],
    };
    const [restored] = parseTurns(serializeTurns([stopped]));

    expect(restored?.stopped).toBe(true);
    expect(restored?.workProgressShape).toEqual(stopped.workProgressShape);
    expect(restored?.activities?.[0]?.status).toBe("running");
    // A malformed pin is dropped on its own; the stop marker belongs only to activity turns.
    const [malformed] = parseTurns(JSON.stringify([{
      ...stopped,
      workProgressShape: { ...stopped.workProgressShape, waves: 9 },
    }]));
    expect(malformed?.workProgressShape).toBeUndefined();
    expect(malformed?.stopped).toBe(true);
    const [message] = parseTurns(JSON.stringify([{
      id: "message", role: "deck", text: "Answer", at: "10:00:01", terminal: true, stopped: true,
    }]));
    expect(message?.stopped).toBeUndefined();
  });

  it("drops browser-local activities with contradictory execution provenance", () => {
    const serialized = JSON.stringify([{
      id: "activity",
      role: "deck",
      kind: "activity",
      text: "Query",
      at: "10:00:00",
      terminal: true,
      activities: [{
        activityId: "query",
        kind: "query",
        status: "completed",
        label: "Query",
        completed: 1,
        total: 1,
        execution: {
          tool: "Ontology query",
          command: "{}",
          inputKind: "query",
          target: {
            interfaceKind: "internal_query",
            service: "core-control-plane",
            component: "OntologyQueryPlanExecutor",
            operation: "object_set_materialization",
            endpoint: { method: "GET", path: "/ontology/graph" },
          },
          redacted: true,
        },
      }],
    }]);

    expect(parseTurns(serialized)[0]?.activities).toBeUndefined();
  });

  it("restores phased activity groups around progress milestones in causal order", () => {
    const turns = [
      {
        id: "activity-1",
        role: "deck" as const,
        kind: "activity" as const,
        text: "Resolve resource",
        at: "10:00:00",
        streaming: false,
        terminal: true,
        activities: [{
          activityId: "resource",
          kind: "resource.resolved",
          status: "completed" as const,
          label: "Resource resolved",
          completed: 1,
          total: 1,
        }],
      },
      {
        id: "milestone-resource",
        role: "deck" as const,
        kind: "message" as const,
        text: "The resource is resolved. I am checking evidence next.",
        at: "10:00:01",
        streaming: false,
        terminal: true,
      },
      {
        id: "activity-2",
        role: "deck" as const,
        kind: "activity" as const,
        text: "Check health",
        at: "10:00:02",
        streaming: false,
        terminal: true,
        activities: [{
          activityId: "health",
          kind: "health.completed",
          status: "completed" as const,
          label: "Resource Health checked",
          completed: 1,
          total: 1,
        }],
      },
    ];

    const parsed = parseTurns(serializeTurns(turns));

    expect(parsed.map((turn) => turn.id)).toEqual([
      "activity-1",
      "milestone-resource",
      "activity-2",
    ]);
    expect(parsed.map((turn) => turn.kind)).toEqual(["activity", "message", "activity"]);
    expect(parsed.filter((turn) => turn.kind === "activity").every(
      (turn) => turn.terminal === true,
    )).toBe(true);
  });

  it("drops a stopped provisional assistant turn", () => {
    const turns = [
      { id: "1", role: "operator" as const, text: "hi", at: "10:00:00" },
      {
        id: "2",
        role: "deck" as const,
        text: "provisional",
        at: "10:00:01",
        streaming: false,
        terminal: false,
      },
    ];

    const parsed = parseTurns(serializeTurns(turns));

    expect(parsed.map((turn) => turn.id)).toEqual(["1"]);
  });

  it("drops empty-text turns", () => {
    const turns = [
      { id: "1", role: "operator" as const, text: "   ", at: "10:00:00" },
      { id: "2", role: "deck" as const, text: "real", at: "10:00:01" },
    ];
    const parsed = parseTurns(serializeTurns(turns));
    expect(parsed).toHaveLength(1);
    expect(parsed[0]!.id).toBe("2");
  });

  it("caps to the most recent maxTurns", () => {
    const turns: PersistedTurn[] = Array.from({ length: 5 }, (_, i) => ({
      id: String(i),
      role: "operator" as const,
      text: `q${i}`,
      at: "10:00:00",
    }));
    const parsed = parseTurns(serializeTurns(turns, 2));
    expect(parsed.map((t) => t.id)).toEqual(["3", "4"]);
  });

  it("uses the default cap when maxTurns is invalid and honors zero", () => {
    const turns: PersistedTurn[] = Array.from({ length: 45 }, (_, index) => ({
      id: String(index),
      role: "operator",
      text: `q${index}`,
      at: "10:00:00",
    }));

    expect(parseTurns(serializeTurns(turns, -1))).toHaveLength(MAX_TRANSCRIPT_TURNS);
    expect(parseTurns(serializeTurns(turns, Number.POSITIVE_INFINITY))).toHaveLength(
      MAX_TRANSCRIPT_TURNS,
    );
    expect(parseTurns(serializeTurns(turns, 0))).toEqual([]);
  });

  it("drops oldest turns until the serialized transcript fits the aggregate cap", () => {
    const turns: PersistedTurn[] = Array.from({ length: 40 }, (_, index) => ({
      id: String(index),
      role: "deck",
      text: "x".repeat(200_000),
      at: "10:00:00",
    }));

    const serialized = serializeTurns(turns);
    expect(serialized.length).toBeLessThanOrEqual(MAX_TRANSCRIPT_JSON_CHARS);
    const parsed = parseTurns(serialized);
    expect(parsed.length).toBeLessThan(40);
    expect(parsed.at(-1)?.id).toBe("39");
  });
});

describe("parseTurns", () => {
  it("returns [] for null, empty, or malformed JSON", () => {
    expect(parseTurns(null)).toEqual([]);
    expect(parseTurns("")).toEqual([]);
    expect(parseTurns("not json")).toEqual([]);
    expect(parseTurns("{}")).toEqual([]);
    expect(parseTurns(" ".repeat(MAX_TRANSCRIPT_JSON_CHARS + 1))).toEqual([]);
  });

  it("drops a malformed full timestamp without dropping the turn", () => {
    const parsed = parseTurns(JSON.stringify([{
      id: "1",
      role: "operator",
      text: "ok",
      at: "10:00:00",
      recordedAt: "not-a-timestamp",
    }]));

    expect(parsed).toHaveLength(1);
    expect(parsed[0]?.recordedAt).toBeUndefined();
  });

  it("skips entries missing required fields or with a bad role", () => {
    const raw = JSON.stringify([
      { id: "1", role: "operator", text: "ok", at: "10:00:00" },
      { id: "2", role: "system", text: "bad role", at: "10:00:00" },
      { role: "deck", text: "no id", at: "10:00:00" },
      { id: "4", role: "deck", at: "10:00:00" },
    ]);
    const parsed = parseTurns(raw);
    expect(parsed).toHaveLength(1);
    expect(parsed[0]!.id).toBe("1");
  });

  it("replays malformed verification counters as bounded unverified metadata", () => {
    const raw = JSON.stringify([{
      id: "1",
      role: "deck",
      text: "answer",
      at: "10:00:00",
      verification: {
        status: "verified",
        authority: "server_read_model",
        checks_completed: 3,
        checks_total: 1,
        evidence_refs: [],
        reason_code: null,
      },
    }]);

    expect(parseTurns(raw)[0]?.verification).toMatchObject({
      status: "unverified",
      checks_completed: 0,
      checks_total: 0,
      reason_code: "malformed_verification_artifact",
    });
  });

  it("does not restore an oversized verification claim array", () => {
    const raw = JSON.stringify([{
      id: "1",
      role: "deck",
      text: "answer",
      at: "10:00:00",
      verification: {
        status: "verified",
        authority: "server_read_model",
        checks_completed: 1,
        checks_total: 1,
        evidence_refs: [],
        reason_code: null,
        claims: Array(65).fill({}),
      },
    }]);

    const verification = parseTurns(raw)[0]?.verification;
    expect(verification?.status).toBe("unverified");
    expect(verification?.claims).toEqual([]);
    expect(verification?.reason_code).toBe("malformed_verification_artifact");
  });

  it("bounds replay turn count and text", () => {
    const turns = Array.from({ length: MAX_TRANSCRIPT_TURNS + 5 }, (_, index) => ({
      id: String(index),
      role: "deck",
      text: index === MAX_TRANSCRIPT_TURNS + 4 ? "x".repeat(256 * 1024 + 1) : `a${index}`,
      at: "10:00:00",
    }));

    const parsed = parseTurns(JSON.stringify(turns));
    expect(parsed).toHaveLength(MAX_TRANSCRIPT_TURNS - 1);
    expect(parsed[0]?.id).toBe("5");
    expect(parsed.at(-1)?.id).toBe(String(MAX_TRANSCRIPT_TURNS + 3));
  });

  it("drops oversized optional replay collections", () => {
    const raw = JSON.stringify([{
      id: "1",
      role: "deck",
      text: "answer",
      at: "10:00:00",
      agent: "A".repeat(65),
      citations: Array(513).fill({ label: "source" }),
      followUps: Array(9).fill("next"),
      activities: [{
        activityId: "activity",
        kind: "read",
        status: "running",
        label: "x".repeat(513),
        completed: 2,
        total: 1,
      }],
    }]);

    const turn = parseTurns(raw)[0];
    expect(turn?.agent).toBeUndefined();
    expect(turn?.citations).toBeUndefined();
    expect(turn?.followUps).toBeUndefined();
    expect(turn?.activities).toBeUndefined();
  });
});
