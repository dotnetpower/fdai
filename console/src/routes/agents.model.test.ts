// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import type { AgentActivityMessage, AgentStatus } from "../hooks/use-agent-stream";
import {
  activeAgentCount,
  currentRuntimeCount,
  AGENT_CONTRACT,
  AGENT_RUNTIME_BINDING,
  AGENT_ROLE,
  agentChatContext,
  agentConversationBriefing,
  engagedGroups,
  incidentsForAgent,
  isEngaged,
  isLiveWorkActivity,
  liveActivityForAgent,
  makeInitialState,
  ORG_CHART,
  PANTHEON,
  reducer,
  runtimeConsumerCount,
} from "./agents.model";

function stateMsg(
  agent: string,
  state: AgentStatus,
  correlation_id: string | null = null,
): Extract<AgentActivityMessage, { type: "agent.state" }> {
  return {
    type: "agent.state",
    agent,
    state,
    ts: "2026-07-12T00:00:00+00:00",
    correlation_id,
    detail: null,
    source: "unknown",
  };
}

function ticketMsg(
  correlation_id: string,
  status: "open" | "investigating" | "resolved",
  rca: string | null = null,
): AgentActivityMessage {
  return {
    type: "incident.ticket",
    ticket_id: "FDAI-1",
    correlation_id,
    status,
    title: "t",
    severity: "high",
    involved_agents: ["Heimdall", "Forseti"],
    rca,
    ts: "2026-07-12T00:00:00+00:00",
    source: "unknown",
  };
}

function turnMsg(
  correlation_id: string,
): Extract<AgentActivityMessage, { type: "conversation.turn" }> {
  return {
    type: "conversation.turn",
    correlation_id,
    from_agent: "Heimdall",
    to_agent: "Forseti",
    kind: "handoff",
    text: "anomaly 0.92",
    ts: "2026-07-12T00:00:00+00:00",
    source: "unknown",
  };
}

function operationalActivity(
  activityId: string,
): Extract<AgentActivityMessage, { type: "agent.operational-activity" }> {
  return {
    type: "agent.operational-activity",
    schema_version: "1.0.0",
    activity_id: activityId,
    idempotency_key: activityId,
    kind: "inventory.scan",
    status: "completed",
    owner_agent: "Huginn",
    producer: "inventory-sync-job",
    observation_domain: null,
    observed_at: "2026-07-12T00:00:00+00:00",
    source: "inventory",
    freshness: "fresh",
    evidence_count: 1,
    duration_ms: 1,
    correlation_id: activityId,
    reason_codes: [],
    execution_authority: false,
  };
}

describe("agents.model", () => {
  it("coalesces structured handler transitions into one terminal activity", () => {
    const started: Extract<AgentActivityMessage, { type: "agent.state" }> = {
      ...stateMsg("Huginn", "collecting", "correlation-1"),
      activity_id: "handler:example",
      activity_correlation_id: "correlation-1",
      phase: "started",
      topic: "fdai.change.events",
      event_id: "event-1",
      event_type: "inventory.resource_changed",
      resource_ref: "scope:example/resource-group/example/providers/compute/vm-example",
      resource_type: "compute-vm",
      started_at: "2026-07-12T00:00:00Z",
    };
    const completed: Extract<AgentActivityMessage, { type: "agent.state" }> = {
      ...started,
      state: "watching",
      correlation_id: null,
      phase: "completed",
      completed_at: "2026-07-12T00:00:00.042Z",
      duration_ms: 42,
    };
    let state = reducer(makeInitialState(), { kind: "message", msg: started });
    state = reducer(state, { kind: "message", msg: completed });

    expect(state.liveActivity).toHaveLength(1);
    expect(state.liveActivity[0]).toMatchObject({
      activityId: "handler:example",
      activityPhase: "completed",
      correlationId: "correlation-1",
      resourceType: "compute-vm",
      durationMs: 42,
    });
    expect(state.agents.Huginn?.state).toBe("watching");
    expect(state.agents.Huginn?.correlationId).toBeNull();
  });

  it("does not append repeated snapshots of the same structured active work", () => {
    const started: Extract<AgentActivityMessage, { type: "agent.state" }> = {
      ...stateMsg("Huginn", "collecting", "correlation-1"),
      activity_id: "handler:example",
      activity_correlation_id: "correlation-1",
      phase: "started",
      topic: "fdai.change.events",
      event_id: "event-1",
      event_type: "inventory.resource_changed",
      resource_ref: "resource-1",
      resource_type: "compute-vm",
      started_at: "2026-07-12T00:00:00Z",
    };
    let state = reducer(makeInitialState(), { kind: "message", msg: started });
    state = reducer(state, {
      kind: "message",
      msg: { ...started, ts: "2026-07-12T00:00:15Z" },
    });

    expect(state.liveActivity).toHaveLength(1);
    expect(state.liveActivity[0]?.activityPhase).toBe("started");
  });

  it("retains distinct structured completions with the same passive detail", () => {
    const completion = (
      activityId: string,
      resourceRef: string,
    ): Extract<AgentActivityMessage, { type: "agent.state" }> => ({
      ...stateMsg("Huginn", "watching"),
      detail: "Processed fdai.change.events",
      activity_id: activityId,
      phase: "completed",
      topic: "fdai.change.events",
      event_id: activityId,
      event_type: "inventory.resource_changed",
      resource_ref: resourceRef,
      resource_type: "compute-vm",
      started_at: "2026-07-12T00:00:00Z",
      completed_at: "2026-07-12T00:00:00.001Z",
      duration_ms: 1,
    });
    let state = reducer(makeInitialState(), {
      kind: "message",
      msg: completion("handler:first", "resource-first"),
    });
    state = reducer(state, {
      kind: "message",
      msg: completion("handler:second", "resource-second"),
    });

    expect(state.liveActivity).toHaveLength(2);
    expect(state.liveActivity.map((event) => event.resourceRef)).toEqual([
      "resource-second",
      "resource-first",
    ]);
  });

  it("retains all 500 hydrated rows across live-first and later deltas", () => {
    const activities = Array.from(
      { length: 500 },
      (_, index) =>
        operationalActivity(`inventory.scan:attempt-${index}:completed`),
    );
    let state = makeInitialState();
    for (const activity of activities.slice(0, 20)) {
      state = reducer(state, { kind: "message", msg: activity });
    }
    state = reducer(state, {
      kind: "hydrate-activity",
      activities,
    });
    for (let index = 0; index < 100; index += 1) {
      state = reducer(state, {
        kind: "message",
        msg: operationalActivity(`inventory.scan:new-${index}:completed`),
      });
    }
    for (let index = 0; index < 100; index += 1) {
      state = reducer(state, {
        kind: "message",
        msg: stateMsg("Huginn", "collecting", `live-${index}`),
      });
    }

    const activityIds = new Set(
      state.liveActivity.flatMap((event) =>
        event.activityId === null ? [] : [event.activityId]
      ),
    );
    expect(state.liveActivity).toHaveLength(700);
    expect(
      activities.every((activity) => activityIds.has(activity.activity_id)),
    ).toBe(true);
    expect(
      state.liveActivity.filter((event) => event.retained === true),
    ).toHaveLength(500);

    for (let index = 100; index < 150; index += 1) {
      state = reducer(state, {
        kind: "message",
        msg: operationalActivity(`inventory.scan:new-${index}:completed`),
      });
    }
    const advancedIds = new Set(
      state.liveActivity.flatMap((event) =>
        event.activityId === null ? [] : [event.activityId]
      ),
    );
    expect(
      Array.from(
        { length: 150 },
        (_, index) => `inventory.scan:new-${index}:completed`,
      ).every((activityId) => advancedIds.has(activityId)),
    ).toBe(true);
    expect(
      state.liveActivity.filter((event) => event.operationalKind !== null),
    ).toHaveLength(600);
    expect(state.liveActivity).toHaveLength(700);
  });

  it("seeds all 15 agents as unobserved", () => {
    const s = makeInitialState();
    expect(Object.keys(s.agents)).toHaveLength(15);
    expect(PANTHEON.every((a) => s.agents[a.name]?.state === "idle")).toBe(true);
    expect(PANTHEON.every((a) => s.agents[a.name]?.observed === false)).toBe(true);
  });

  it("applies an agent.state transition", () => {
    let s = makeInitialState();
    s = reducer(s, { kind: "message", msg: stateMsg("Heimdall", "collecting", "inc-1") });
    expect(s.agents.Heimdall?.state).toBe("collecting");
    expect(s.agents.Heimdall?.observed).toBe(true);
    expect(s.agents.Heimdall?.correlationId).toBe("inc-1");
  });

  it("records routine operational work without creating an incident", () => {
    const state = reducer(makeInitialState(), {
      kind: "message",
      msg: {
        type: "agent.operational-activity",
        schema_version: "1.0.0",
        activity_id: "inventory.scan:attempt-1:completed",
        idempotency_key: "inventory.scan:attempt-1:completed",
        kind: "inventory.scan",
        status: "completed",
        owner_agent: "Huginn",
        producer: "inventory-sync-job",
        observation_domain: null,
        observed_at: "2026-07-12T00:00:00+00:00",
        source: "azure-resource-graph",
        freshness: "fresh",
        evidence_count: 12,
        duration_ms: 50,
        correlation_id: "attempt-1",
        reason_codes: [],
        execution_authority: false,
      },
    });

    expect(state.liveActivity[0]?.operationalKind).toBe("inventory.scan");
    expect(state.agents.Huginn?.state).toBe("watching");
    expect(state.agents.Huginn?.detail).toContain("inventory-sync-job");
    expect(state.incidentOrder).toEqual([]);
  });

  it("hydrates durable work before live events and deduplicates by activity id", () => {
    const activity = {
      type: "agent.operational-activity" as const,
      schema_version: "1.0.0" as const,
      activity_id: "current-state.read:read-1:completed",
      idempotency_key: "current-state.read:read-1:completed",
      kind: "current-state.read" as const,
      status: "completed" as const,
      owner_agent: "Heimdall" as const,
      producer: "core-control-plane" as const,
      observation_domain: null,
      observed_at: "2026-07-12T00:00:00+00:00",
      source: "read-investigation",
      freshness: "fresh" as const,
      evidence_count: 1,
      duration_ms: 10,
      correlation_id: "read-1",
      reason_codes: [],
      execution_authority: false as const,
    };
    let state = reducer(makeInitialState(), {
      kind: "hydrate-activity",
      activities: [activity],
    });
    expect(state.liveActivity[0]?.source).toBe("replay");
    state = reducer(state, { kind: "message", msg: activity });

    expect(state.liveActivity).toHaveLength(1);
    expect(state.liveActivity[0]?.source).toBe("runtime-observed");
    expect(state.agents.Heimdall?.state).toBe("watching");
    const afterLive = state;
    state = reducer(state, { kind: "message", msg: activity });
    expect(state).toBe(afterLive);
  });

  it("retains observed state transitions as newest-first live activity", () => {
    let s = makeInitialState();
    s = reducer(s, { kind: "message", msg: stateMsg("Huginn", "watching") });
    s = reducer(s, { kind: "message", msg: stateMsg("Huginn", "collecting", "inc-1") });
    s = reducer(s, { kind: "message", msg: stateMsg("Huginn", "watching") });

    expect(s.liveActivity.map((event) => event.state)).toEqual([
      "watching",
      "collecting",
      "watching",
    ]);
    expect(s.liveActivity.map((event) => event.sequence)).toEqual([3, 2, 1]);
    expect(s.liveActivity.every((event) => event.agent === "Huginn")).toBe(true);
    expect(liveActivityForAgent(s.liveActivity, "Huginn")).toHaveLength(3);
    expect(liveActivityForAgent(s.liveActivity, "Forseti")).toHaveLength(0);
    expect(s.liveActivity.filter(isLiveWorkActivity).map((event) => event.state))
      .toEqual(["collecting"]);
  });

  it("reduces a stream burst in one action without losing distinct transitions", () => {
    const message = stateMsg("Huginn", "collecting", "inc-1");
    const state = reducer(makeInitialState(), {
      kind: "messages",
      messages: [
        stateMsg("Huginn", "watching"),
        message,
        message,
        { ...message, state: "watching", correlation_id: null },
      ],
    });

    expect(state.liveActivity.map((event) => event.state)).toEqual([
      "watching",
      "collecting",
      "watching",
    ]);
    expect(state.nextLiveActivitySequence).toBe(4);
    expect(state.agents.Huginn?.state).toBe("watching");
  });

  it("keeps runtime initialization snapshots out of activity while refreshing state", () => {
    let state = makeInitialState();
    for (let cycle = 1; cycle <= 3; cycle += 1) {
      for (const agent of PANTHEON) {
        state = reducer(state, {
          kind: "message",
          msg: {
            type: "agent.state",
            agent: agent.name,
            state: agent.name === "Huginn" || agent.name === "Heimdall" ? "watching" : "idle",
            ts: `2026-07-12T00:00:0${cycle}+00:00`,
            correlation_id: null,
            detail: "Runtime agent initialized",
            source: "runtime-observed",
          },
        });
      }
    }

    expect(state.liveActivity).toEqual([]);
    expect(state.nextLiveActivitySequence).toBe(1);
    expect(state.agents.Odin?.since).toBe("2026-07-12T00:00:01+00:00");
    expect(state.agents.Huginn?.since).toBe("2026-07-12T00:00:01+00:00");
  });

  it("advances state time when passive detail changes", () => {
    let state = makeInitialState();
    state = reducer(state, {
      kind: "message",
      msg: stateMsg("Huginn", "watching"),
    });
    state = reducer(state, {
      kind: "message",
      msg: {
        ...stateMsg("Huginn", "watching"),
        ts: "2026-07-12T00:00:15+00:00",
        detail: "Processed fdai.change.events",
      },
    });

    expect(state.agents.Huginn?.since).toBe("2026-07-12T00:00:15+00:00");
  });

  it("ignores an exact duplicate active frame but retains a later observation", () => {
    let state = makeInitialState();
    const message = stateMsg("Forseti", "analyzing", "inc-1");
    state = reducer(state, { kind: "message", msg: message });
    const afterFirst = state;
    state = reducer(state, { kind: "message", msg: message });

    expect(state).toBe(afterFirst);

    state = reducer(state, {
      kind: "message",
      msg: { ...message, ts: "2026-07-12T00:00:15+00:00" },
    });

    expect(state.liveActivity).toHaveLength(2);
    expect(state.liveActivity.map((event) => event.sequence)).toEqual([2, 1]);
  });

  it("ignores state frames outside the fixed pantheon", () => {
    const initial = makeInitialState();
    const next = reducer(initial, {
      kind: "message",
      msg: stateMsg("UnknownAgent", "collecting", "inc-1"),
    });

    expect(next).toBe(initial);
    expect(Object.keys(next.agents)).toHaveLength(15);
    expect(next.agents.UnknownAgent).toBeUndefined();
  });

  it("opens then resolves an incident, preserving the rca", () => {
    let s = makeInitialState();
    const openedMessage = ticketMsg("inc-1", "open");
    s = reducer(s, { kind: "message", msg: openedMessage });
    const openedState = s;
    s = reducer(s, { kind: "message", msg: openedMessage });
    expect(s).toBe(openedState);
    expect(s.incidentOrder).toEqual(["inc-1"]);
    expect(s.incidents["inc-1"]?.status).toBe("open");
    s = reducer(s, { kind: "message", msg: ticketMsg("inc-1", "investigating", "root cause X") });
    s = reducer(s, { kind: "message", msg: ticketMsg("inc-1", "resolved", "root cause X") });
    expect(s.incidents["inc-1"]?.status).toBe("resolved");
    expect(s.incidents["inc-1"]?.rca).toBe("root cause X");
    // Still a single incident (upsert, not duplicate).
    expect(s.incidentOrder).toEqual(["inc-1"]);
  });

  it("accumulates conversation turns on an incident", () => {
    let s = makeInitialState();
    s = reducer(s, { kind: "message", msg: ticketMsg("inc-1", "open") });
    s = reducer(s, { kind: "message", msg: turnMsg("inc-1") });
    s = reducer(s, {
      kind: "message",
      msg: { ...turnMsg("inc-1"), ts: "2026-07-12T00:00:01+00:00" },
    });
    expect(s.incidents["inc-1"]?.turns).toHaveLength(2);
  });

  it("deduplicates and bounds retained incident conversation turns", () => {
    let state = makeInitialState();
    state = reducer(state, { kind: "message", msg: ticketMsg("inc-1", "open") });

    const duplicate = turnMsg("inc-1");
    state = reducer(state, { kind: "message", msg: duplicate });
    const afterFirst = state;
    state = reducer(state, { kind: "message", msg: duplicate });
    expect(state).toBe(afterFirst);

    state = reducer(state, {
      kind: "message",
      msg: { ...duplicate, text: "intervening turn", ts: "2026-07-12T00:00:01+00:00" },
    });
    const afterIntervening = state;
    state = reducer(state, { kind: "message", msg: duplicate });
    expect(state).toBe(afterIntervening);

    for (let index = 1; index <= 110; index += 1) {
      state = reducer(state, {
        kind: "message",
        msg: {
          ...turnMsg("inc-1"),
          text: `turn-${index}`,
          ts: new Date(Date.UTC(2026, 6, 12, 0, 0, index)).toISOString(),
        },
      });
    }

    const turns = state.incidents["inc-1"]?.turns ?? [];
    expect(turns).toHaveLength(100);
    expect(turns[0]?.text).toBe("turn-11");
    expect(turns.at(-1)?.text).toBe("turn-110");
  });

  it("seeds a stub incident when a turn arrives before its ticket", () => {
    let s = makeInitialState();
    s = reducer(s, { kind: "message", msg: turnMsg("inc-9") });
    expect(s.incidents["inc-9"]?.turns).toHaveLength(1);
    expect(s.incidents["inc-9"]?.involved).toEqual(["Heimdall", "Forseti"]);
    expect(incidentsForAgent(s, "Heimdall").map((incident) => incident.correlationId))
      .toEqual(["inc-9"]);
    expect(s.incidentOrder).toEqual(["inc-9"]);
  });

  it("adds known turn participants to an existing incident once", () => {
    let s = makeInitialState();
    s = reducer(s, { kind: "message", msg: ticketMsg("inc-1", "open") });
    s = reducer(s, { kind: "message", msg: turnMsg("inc-1") });
    s = reducer(s, { kind: "message", msg: turnMsg("inc-1") });

    expect(s.incidents["inc-1"]?.involved).toEqual(["Heimdall", "Forseti"]);
  });

  it("prunes turn-first incident stubs outside the retention window", () => {
    let s = makeInitialState();
    for (let index = 0; index < 31; index += 1) {
      s = reducer(s, { kind: "message", msg: turnMsg(`inc-${index}`) });
    }

    expect(s.incidentOrder).toHaveLength(30);
    expect(Object.keys(s.incidents)).toHaveLength(30);
    expect(s.incidents["inc-0"]).toBeUndefined();
    expect(s.incidentOrder[0]).toBe("inc-30");
  });

  it("counts engaged (non-idle, non-watching) agents", () => {
    let s = makeInitialState();
    s = reducer(s, { kind: "message", msg: stateMsg("Heimdall", "collecting") });
    s = reducer(s, { kind: "message", msg: stateMsg("Huginn", "watching") });
    s = reducer(s, { kind: "message", msg: stateMsg("Forseti", "analyzing") });
    expect(activeAgentCount(s)).toBe(2);
  });

  it("resets to the initial state", () => {
    let s = makeInitialState();
    s = reducer(s, { kind: "message", msg: ticketMsg("inc-1", "open") });
    s = reducer(s, { kind: "reset" });
    expect(s.incidentOrder).toHaveLength(0);
  });

  it("hydrates real incident history without overwriting a newer live frame", () => {
    let s = makeInitialState();
    s = reducer(s, { kind: "message", msg: ticketMsg("inc-live", "resolved") });
    s = reducer(s, {
      kind: "hydrate",
      incidents: [
        {
          correlation_id: "inc-history",
          incident_id: null,
          incident_number: "INC-202608-0000",
          ticket_id: null,
          title: "Historical HIL",
          title_source: "recorded_title",
          source: null,
          response_plan: null,
          severity: "high",
          status: "in_progress",
          status_source: "audit_projection",
          lifecycle_state: null,
          target_ref: null,
          disposition: "awaiting_hil",
          verdict: "hil",
          vertical: "change_safety",
          opened_at: "2026-07-11T00:00:00+00:00",
          last_updated_at: "2026-07-12T00:00:00+00:00",
          latest_mode: "shadow",
          history_count: 8,
          involved_agents: ["Heimdall", "Forseti", "Var"],
        },
      ],
    });
    expect(s.incidentOrder).toEqual(["inc-history", "inc-live"]);
    expect(s.incidents["inc-history"]?.status).toBe("investigating");
    expect(s.incidents["inc-history"]?.ticketId).toBe("INC-202608-0000");
    expect(s.incidents["inc-history"]?.involved).toEqual(["Heimdall", "Forseti", "Var"]);
    expect(s.incidents["inc-live"]?.status).toBe("resolved");
    expect(s.agents.Var?.state).toBe("approving");
    expect(s.agents.Var?.observed).toBe(true);
    expect(s.agents.Var?.correlationId).toBe("inc-history");
  });
});

describe("agents.model engagement helpers", () => {
  it("does not claim a current runtime count after the stream closes", () => {
    expect(currentRuntimeCount(true, 3)).toBe(3);
    expect(currentRuntimeCount(false, 3)).toBeNull();
  });

  it("distinguishes perpetual consumers from adapter and schedule driven agents", () => {
    expect(runtimeConsumerCount()).toBe(12);
    expect(AGENT_RUNTIME_BINDING.Huginn).toBe("raw ingress subscriber");
    expect(AGENT_RUNTIME_BINDING.Heimdall).toBe("event-bus subscriber");
    expect(AGENT_RUNTIME_BINDING.Njord).toBe("external adapter");
    expect(AGENT_RUNTIME_BINDING.Freyr).toBe("external adapter");
    expect(AGENT_RUNTIME_BINDING.Loki).toBe("scheduled trigger");
  });

  it("stores the streamed detail on the agent node", () => {
    let s = makeInitialState();
    s = reducer(s, {
      kind: "message",
      msg: {
        type: "agent.state",
        agent: "Forseti",
        state: "analyzing",
        ts: "2026-07-12T00:00:00+00:00",
        correlation_id: "inc-1",
        detail: "root-cause reasoning",
        source: "runtime-observed",
      },
    });
    expect(s.agents.Forseti?.detail).toBe("root-cause reasoning");
    expect(isEngaged(s.agents.Forseti!)).toBe(true);
    expect(isEngaged(s.agents.Odin!)).toBe(false);
  });

  it("groups engaged agents by the incident they work on", () => {
    let s = makeInitialState();
    s = reducer(s, { kind: "message", msg: ticketMsg("inc-1", "open") });
    s = reducer(s, { kind: "message", msg: stateMsg("Heimdall", "collecting", "inc-1") });
    s = reducer(s, { kind: "message", msg: stateMsg("Forseti", "analyzing", "inc-1") });
    // Watching / idle / correlation-less agents are excluded.
    s = reducer(s, { kind: "message", msg: stateMsg("Huginn", "watching", "inc-1") });
    s = reducer(s, { kind: "message", msg: stateMsg("Thor", "executing", null) });

    const groups = engagedGroups(s);
    expect(groups).toHaveLength(1);
    expect(groups[0]?.correlationId).toBe("inc-1");
    expect(groups[0]?.agents).toEqual(["Forseti", "Heimdall"]); // sorted
    expect(groups[0]?.incident?.ticketId).toBe("FDAI-1");
  });

  it("returns one group per concurrent incident, newest first", () => {
    let s = makeInitialState();
    s = reducer(s, { kind: "message", msg: ticketMsg("inc-old", "open") });
    s = reducer(s, { kind: "message", msg: ticketMsg("inc-new", "open") });
    s = reducer(s, { kind: "message", msg: stateMsg("Heimdall", "collecting", "inc-old") });
    s = reducer(s, { kind: "message", msg: stateMsg("Thor", "executing", "inc-new") });

    const groups = engagedGroups(s);
    expect(groups.map((g) => g.correlationId)).toEqual(["inc-new", "inc-old"]);
  });

  it("returns no groups when the pantheon is at rest", () => {
    const s = makeInitialState();
    expect(engagedGroups(s)).toEqual([]);
  });

  it("tracks completed handler counts and last duration per agent", async () => {
    const { completedHandlerCountForAgent, lastHandlerDurationMsForAgent } = await import(
      "./agents.model"
    );
    let s = makeInitialState();
    s = reducer(s, {
      kind: "message",
      msg: {
        ...stateMsg("Forseti", "idle"),
        detail: "Processed object.event",
        activity_id: "handler:forseti-1",
        phase: "completed",
        topic: "object.event",
        event_id: "evt-1",
        event_type: "metric.anomaly",
        started_at: "2026-07-12T00:00:00Z",
        completed_at: "2026-07-12T00:00:00.015Z",
        duration_ms: 15,
      },
    });
    expect(completedHandlerCountForAgent(s, "Forseti")).toBe(1);
    expect(lastHandlerDurationMsForAgent(s, "Forseti")).toBe(15);
    expect(completedHandlerCountForAgent(s, "Odin")).toBe(0);
    expect(lastHandlerDurationMsForAgent(s, "Odin")).toBeNull();

    const { agentActivitySummary, recentlyCompletedAgents } = await import("./agents.model");
    expect(agentActivitySummary(s, "Forseti")).toEqual({
      incidentsCount: 0,
      completedHandlerCount: 1,
      lastDurationMs: 15,
    });
    expect(
      recentlyCompletedAgents(s, 5_000, Date.parse("2026-07-12T00:00:01Z")),
    ).toEqual(["Forseti"]);
  });
});

describe("agents.model org chart + agent events", () => {
  it("has a role card for every one of the 15 agents", () => {
    for (const { name } of PANTHEON) {
      expect(AGENT_ROLE[name], name).toBeDefined();
      expect(AGENT_ROLE[name]?.title.length).toBeGreaterThan(0);
      expect(AGENT_CONTRACT[name], name).toBeDefined();
      expect(AGENT_CONTRACT[name]?.owns.length).toBeGreaterThan(0);
    }
  });

  it("preserves the fixed ownership and safety boundaries", () => {
    expect(AGENT_CONTRACT.Forseti?.owns).toEqual([
      "Verdict", "SecurityEvent", "ArbitrationRequest",
    ]);
    expect(AGENT_CONTRACT.Heimdall?.owns).toContain("ForecastOutcome");
    expect(AGENT_CONTRACT.Bragi?.owns).toContain("UserPreference");
    expect(AGENT_CONTRACT.Forseti?.hotPathLlm).toBe(true);
    expect(AGENT_CONTRACT.Bragi?.hotPathLlm).toBe(true);
    expect(AGENT_CONTRACT.Norns?.offPathLlm).toBe(true);
    expect(AGENT_CONTRACT.Saga?.hardDependency).toBe(true);
    expect(AGENT_CONTRACT.Vidar?.hardDependency).toBe(true);
  });

  it("org chart places every agent exactly once, rooted at Odin", () => {
    const placed = [ORG_CHART.root, ...ORG_CHART.staff];
    for (const line of ORG_CHART.lines) placed.push(line.manager, ...line.reports);
    expect(placed).toHaveLength(15);
    expect(new Set(placed).size).toBe(15);
    expect(placed).toContain("Odin");
    // Every placed name is a real pantheon agent.
    const known = new Set(PANTHEON.map((a) => a.name));
    for (const n of placed) expect(known.has(n), n).toBe(true);
  });

  it("reportsTo lines match the org chart structure", () => {
    expect(AGENT_ROLE.Odin?.reportsTo).toBeNull();
    for (const line of ORG_CHART.lines) {
      expect(AGENT_ROLE[line.manager]?.reportsTo).toBe("Odin");
      for (const r of line.reports) {
        expect(AGENT_ROLE[r]?.reportsTo).toBe(line.manager);
      }
    }
    for (const s of ORG_CHART.staff) {
      expect(AGENT_ROLE[s]?.reportsTo).toBe("Odin");
      expect(AGENT_ROLE[s]?.staff).toBe(true);
    }
  });

  it("lists the incidents an agent participates in, newest first", () => {
    let s = makeInitialState();
    // Two incidents; Forseti is involved in both, Loki only in the second.
    s = reducer(s, {
      kind: "message",
      msg: {
        type: "incident.ticket",
        ticket_id: "FDAI-1",
        correlation_id: "inc-1",
        status: "open",
        title: "first",
        severity: "high",
        involved_agents: ["Heimdall", "Forseti"],
        rca: null,
        ts: "2026-07-12T00:00:00+00:00",
        source: "runtime-observed",
      },
    });
    s = reducer(s, {
      kind: "message",
      msg: {
        type: "incident.ticket",
        ticket_id: "FDAI-2",
        correlation_id: "inc-2",
        status: "open",
        title: "second",
        severity: "medium",
        involved_agents: ["Forseti", "Loki"],
        rca: null,
        ts: "2026-07-12T00:00:01+00:00",
        source: "runtime-observed",
      },
    });
    const forseti = incidentsForAgent(s, "Forseti").map((i) => i.correlationId);
    expect(forseti).toEqual(["inc-2", "inc-1"]); // newest first
    const loki = incidentsForAgent(s, "Loki").map((i) => i.correlationId);
    expect(loki).toEqual(["inc-2"]);
    expect(incidentsForAgent(s, "Bragi")).toEqual([]);
  });

  it("builds a grounded chat context for an agent from its recent work", () => {
    const node = {
      name: "Forseti",
      layer: "judge" as const,
      state: "analyzing" as const,
      observed: true,
      correlationId: "inc-1",
      since: "2026-07-12T00:00:00+00:00",
      detail: null,
    };
    const incidents = [
      {
        correlationId: "inc-1",
        ticketId: "FDAI-1",
        title: "AKS pod restart storm",
        severity: "high",
        status: "resolved" as const,
        involved: ["Forseti"],
        rca: "scheduled chaos experiment",
        turns: [],
        updatedAt: "2026-07-12T00:00:00+00:00",
      },
    ];
    const ctx = agentChatContext(node, incidents);
    expect(ctx).toContain("Forseti");
    expect(ctx).toContain("Judge"); // role title
    expect(ctx).toContain("FDAI-1");
    expect(ctx).toContain("scheduled chaos experiment"); // RCA injected
    expect(ctx).toContain("analyzing"); // live state
  });

  it("notes when an agent has no incidents in its chat context", () => {
    const node = {
      name: "Bragi",
      layer: "conversational" as const,
      state: "idle" as const,
      observed: false,
      correlationId: null,
      since: "",
      detail: null,
    };
    expect(agentChatContext(node, [])).toContain("has not participated in any incident");
    const briefing = agentConversationBriefing(node, []);
    expect(briefing).toContain("**Bragi has no current runtime signal.**");
    expect(briefing).toContain("**Current work:** Unavailable without a runtime signal.");
    expect(briefing).not.toContain("Bragi is idle");
  });

  it("builds an operator briefing from observed current work and incident totals", () => {
    const node = {
      name: "Heimdall",
      layer: "sensing" as const,
      state: "analyzing" as const,
      observed: true,
      correlationId: null,
      since: "2026-07-29T03:00:00Z",
      detail: "Processing object.event",
    };
    const incidents = [
      {
        correlationId: "corr-1",
        ticketId: "INC-1",
        title: "Discovery coverage gap",
        severity: "high",
        status: "investigating" as const,
        involved: ["Heimdall"],
        rca: null,
        turns: [],
        updatedAt: "2026-07-29T03:00:00Z",
      },
      {
        correlationId: "corr-2",
        ticketId: "INC-2",
        title: "New signal",
        severity: "unknown",
        status: "open" as const,
        involved: ["Heimdall"],
        rca: null,
        turns: [],
        updatedAt: "2026-07-29T02:00:00Z",
      },
    ];

    const briefing = agentConversationBriefing(node, incidents);

    expect(briefing).toContain("**Heimdall is analyzing.**");
    expect(briefing).toContain("**Current work:** Processing object.event.");
    expect(briefing).toContain("2 incidents - 1 investigating, 1 open; 1 high severity");
    expect(briefing).toContain("**Evidence:** Runtime observed.");
    expect(briefing).not.toContain("Context for a conversation");
    expect(briefing).not.toContain("Reports to");
    expect(briefing).not.toContain("corr-1");
    expect(briefing).not.toContain("\n\n");
  });

  it("coalesces started and completed operational activities for the same instance", () => {
    const started = {
      ...operationalActivity("inventory.scan:attempt-42:started"),
      status: "started" as const,
      observed_at: "2026-07-12T00:00:00+00:00",
    };
    const completed = {
      ...operationalActivity("inventory.scan:attempt-42:completed"),
      status: "completed" as const,
      observed_at: "2026-07-12T00:00:02+00:00",
    };
    let state = reducer(makeInitialState(), { kind: "message", msg: started });
    expect(state.liveActivity).toHaveLength(1);
    expect(state.liveActivity[0]?.activityId).toBe("inventory.scan:attempt-42:started");

    state = reducer(state, { kind: "message", msg: completed });
    expect(state.liveActivity).toHaveLength(1);
    expect(state.liveActivity[0]?.activityId).toBe("inventory.scan:attempt-42:completed");
  });
});
