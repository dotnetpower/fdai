// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, test } from "vitest";
import type { LiveStageEvent } from "../hooks/use-live-stream";
import {
  liveSelectionState,
  applyEvent,
  HIL_RETENTION_MS,
  isTileStuck,
  makeInitialState,
  matchesFilter,
  pickSlot,
  reducer,
} from "./live.model";
import { appendLiveBacklog, drainLiveBacklog, liveTraceHref } from "./live";
import {
  authorityModeHelp,
  authorityModeLabel,
  evidenceStatusLabel,
  liveControlState,
} from "./live.tiles";
import {
  liveObservationPresentation,
  mergeLiveObservations,
} from "./live.observations";
import { summarizeCurrentDecisionMix } from "./live.view-model";

describe("live event selection", () => {
  test("merges authoritative observation activity by id and newest timestamp", () => {
    const base = {
      type: "agent.operational-activity",
      schema_version: "1.1.0",
      idempotency_key: "observation:one",
      kind: "observation",
      status: "completed",
      owner_agent: "Heimdall",
      producer: "observation-campaign-job",
      observation_domain: "metrics",
      source: "metrics",
      freshness: "fresh",
      evidence_count: 2,
      duration_ms: 12,
      correlation_id: "campaign-1",
      reason_codes: [],
      execution_authority: false,
    } as const;
    const started = {
      ...base,
      activity_id: "observation:one:started",
      idempotency_key: "observation:one:started",
      status: "started" as const,
      observed_at: "2026-09-07T03:00:00Z",
    };
    const completed = {
      ...base,
      activity_id: "observation:one:completed",
      idempotency_key: "observation:one:completed",
      observed_at: "2026-09-07T03:01:00Z",
    };
    const newer = {
      ...base,
      activity_id: "observation:two",
      idempotency_key: "observation:two",
      correlation_id: "campaign-2",
      observed_at: "2026-09-07T03:02:00Z",
    };

    expect(
      mergeLiveObservations([started], [completed, newer, newer], 2)
        .map((item) => item.activity_id),
    ).toEqual(["observation:two", "observation:one:completed"]);
    expect(() => mergeLiveObservations([], [], 0)).toThrow("positive integer");
  });

  test("keeps streamed items visible when durable history is unavailable", () => {
    expect(liveObservationPresentation("unavailable", "open", 1)).toBe("items");
    expect(liveObservationPresentation("unavailable", "open", 0)).toBe("waiting");
    expect(liveObservationPresentation("unavailable", "closed", 0)).toBe("unavailable");
  });

  test("supports a larger Sample-only pool without changing the default", () => {
    expect(makeInitialState().tiles).toHaveLength(12);
    expect(makeInitialState(30).tiles).toHaveLength(30);
    expect(() => makeInitialState(0)).toThrow("positive integer");
  });

  test("seeds a distributed three-event-per-second history", () => {
    const now = Date.parse("2026-09-01T09:00:00Z");
    const state = reducer(makeInitialState(30), {
      kind: "seed-rate",
      now,
      per_tier_per_second: 1,
    });

    expect(state.ratePings).toHaveLength(180);
    expect(state.rateBuckets.t0.slice(0, 4)).toEqual([2, 1, 1, 2]);
    expect(state.rateBuckets.t1.slice(0, 4)).toEqual([1, 1, 2, 0]);
    expect(state.rateBuckets.t2.slice(0, 4)).toEqual([0, 1, 0, 1]);
    expect(
      state.rateBuckets.t0.reduce((sum, value) => sum + value, 0)
      + state.rateBuckets.t1.reduce((sum, value) => sum + value, 0)
      + state.rateBuckets.t2.reduce((sum, value) => sum + value, 0),
    ).toBe(180);
  });

  test("links a recent outcome to correlation-scoped Trace evidence", () => {
    expect(liveTraceHref("corr-1")).toBe("/trace?correlation=corr-1");
  });

  test("distinguishes waiting, selected, and unavailable deep links", () => {
    expect(liveSelectionState(null, null, 0)).toBe("none");
    expect(liveSelectionState("event-1", null, 0)).toBe("waiting");
    expect(liveSelectionState("event-1", {} as never, 0)).toBe("selected");
    expect(liveSelectionState("event-1", null, 1)).toBe("unavailable");
  });
});

describe("live frame backlog", () => {
  test("preserves arrival order across bounded drains", () => {
    const events = [
      { ...stageEvent("ingest", {}), event_id: "one" },
      { ...stageEvent("route", {}), event_id: "two" },
      { ...stageEvent("audit", {}), event_id: "three" },
    ];
    const first = drainLiveBacklog(events, 2);
    expect(first.drained.map((event) => event.event_id)).toEqual(["one", "two"]);
    expect(first.remaining.map((event) => event.event_id)).toEqual(["three"]);
  });

  test("retains newest frames and reports bounded overflow", () => {
    const one = { ...stageEvent("ingest", {}), event_id: "one" };
    const two = { ...stageEvent("route", {}), event_id: "two" };
    const three = { ...stageEvent("audit", {}), event_id: "three" };
    const result = appendLiveBacklog([one, two], three, 2);
    expect(result.backlog.map((event) => event.event_id)).toEqual(["two", "three"]);
    expect(result.dropped).toBe(1);
  });
});

function stageEvent(
  stage: LiveStageEvent["stage"],
  detail: Record<string, unknown>,
): LiveStageEvent {
  return {
    event_id: "evt-live-1",
    correlation_id: "corr-live-1",
    stage,
    phase: "done",
    source: "runtime-observed",
    ts: "2026-07-15T00:00:00.000Z",
    detail,
  };
}

describe("Live cockpit model", () => {
  test("summarizes gate and tier mix from the bounded current tile pool", () => {
    let state = makeInitialState(3);
    state = applyEvent(state, stageEvent("route", { tier: "t0" }));
    state = applyEvent(state, stageEvent("gate", { gate_decision: "hil" }));
    state = applyEvent(state, {
      ...stageEvent("route", { tier: "t1" }),
      event_id: "evt-live-2",
      correlation_id: "corr-live-2",
    });
    state = applyEvent(state, {
      ...stageEvent("gate", { gate_decision: "auto" }),
      event_id: "evt-live-2",
      correlation_id: "corr-live-2",
    });

    expect(summarizeCurrentDecisionMix(state.tiles)).toEqual({
      tierCounts: { t0: 1, t1: 1, t2: 0 },
      gateCounts: { auto: 1, hil: 1, abstain: 0, deny: 0 },
      tierTotal: 2,
      gateTotal: 2,
      unroutedCount: 0,
      autoShare: 50,
    });
  });

  test("counts abstained routes separately from the T0/T1/T2 tier mix", () => {
    const state = applyEvent(
      makeInitialState(3),
      stageEvent("route", { routed_to: "abstain" }),
    );

    expect(summarizeCurrentDecisionMix(state.tiles)).toMatchObject({
      tierCounts: { t0: 0, t1: 0, t2: 0 },
      tierTotal: 0,
      unroutedCount: 1,
    });
  });

  test("replay resets bounded activity and selection while preserving the current filter", () => {
    const populated = applyEvent(makeInitialState(3), stageEvent("route", { tier: "t0" }));
    const reset = reducer({
      ...populated,
      filter: "deny",
      selectedEventId: "evt-live-1",
    }, { kind: "reset" });
    expect(reset.tiles).toEqual([null, null, null]);
    expect(reset.selectedEventId).toBeNull();
    expect(reset.filter).toBe("deny");
    expect(reset.ratePings).toHaveLength(0);
  });

  test("retains correlation and execution mode across stage frames", () => {
    let state = makeInitialState();
    state = applyEvent(state, stageEvent("route", { tier: "t0" }));
    state = applyEvent(state, stageEvent("execute", { mode: "enforce" }));
    state = applyEvent(state, stageEvent("audit", { outcome: "executed" }));

    const tile = state.tiles.find((candidate) => candidate?.event_id === "evt-live-1");
    expect(tile?.correlation_id).toBe("corr-live-1");
    expect(tile?.mode).toBe("enforce");
    expect(tile?.completed).toBe(true);
  });

  test("preserves authoritative work context without inferring missing fields", () => {
    let state = makeInitialState();
    state = applyEvent(
      state,
      stageEvent("gate", {
        tier: "t2",
        mode: "shadow",
        autonomy: "A0",
        resource_type: "compute.vm",
        scope: "example-scope",
        target: "example-target",
        reason: "Policy evidence requires review",
        risk: "medium",
        impact: "one resource",
      }),
    );

    const tile = state.tiles.find((candidate) => candidate?.event_id === "evt-live-1");
    expect(tile).toMatchObject({
      autonomy: "A0",
      target: "example-target",
      reason: "Policy evidence requires review",
      risk: "medium",
      impact: "one resource",
    });
  });

  test("explains explicit authority without inventing a missing autonomy class", () => {
    let state = makeInitialState();
    state = applyEvent(
      state,
      stageEvent("gate", {
        autonomy: "A3-H",
        mode: "gated",
        gate_decision: "hil",
      }),
    );
    const explicit = state.tiles.find((candidate) => candidate?.event_id === "evt-live-1");
    expect(explicit && authorityModeLabel(explicit)).toBe("A3-H · GATED");
    expect(explicit && authorityModeHelp(explicit)).toContain("human approval");
    expect(explicit && liveControlState(explicit)).toMatchObject({
      policy: "Approval",
      authority: "A3-H",
      execution: "Not dispatched",
    });

    state = makeInitialState();
    state = applyEvent(state, stageEvent("route", { tier: "t0" }));
    const missing = state.tiles.find((candidate) => candidate?.event_id === "evt-live-1");
    expect(missing && authorityModeLabel(missing)).toBe("Pending");
    expect(missing && authorityModeHelp(missing)).toContain("has not published an exact autonomy class");
  });

  test("shows an approved HIL action as executed only with independent effect evidence", () => {
    let state = makeInitialState();
    state = applyEvent(
      state,
      stageEvent("gate", {
        autonomy: "A3-H",
        mode: "gated",
        gate_decision: "hil",
        approval_status: "approved",
      }),
    );
    state = applyEvent(
      state,
      stageEvent("execute", {
        provider_status: "accepted",
      }),
    );
    state = applyEvent(
      state,
      stageEvent("audit", {
        observation_status: "verified",
        reconciliation_status: "effect_verified",
        recovery_status: "not_required",
        outcome: "effect_verified",
      }),
    );

    const tile = state.tiles.find((candidate) => candidate?.event_id === "evt-live-1");
    expect(tile).toMatchObject({
      approval_status: "approved",
      provider_status: "accepted",
      observation_status: "verified",
      reconciliation_status: "effect_verified",
      recovery_status: "not_required",
    });

    expect(tile && liveControlState(tile)).toMatchObject({
      policy: "Approval",
      authority: "A3-H",
      execution: "Completed",
      effect: "Effect independently verified",
    });
  });

  test("falls back to a readable raw status instead of exposing an i18n key", () => {
    expect(evidenceStatusLabel("approval", "rejected")).toBe("rejected");
    expect(evidenceStatusLabel("provider", undefined)).toBe("Not observed");
  });

  test("uses the terminal event decision and counts a replay only once", () => {
    let state = makeInitialState();
    state = applyEvent(
      state,
      stageEvent("gate", {
        action_type: "remediate.first",
        gate_decision: "auto",
      }),
    );
    state = applyEvent(
      state,
      stageEvent("gate", {
        action_type: "remediate.second",
        gate_decision: "deny",
      }),
    );
    const terminal = stageEvent("audit", {
      outcome: "denied",
      decision: "deny",
      mode: "shadow",
    });
    state = applyEvent(state, terminal);
    state = applyEvent(state, terminal);

    const tile = state.tiles.find((candidate) => candidate?.event_id === "evt-live-1");
    expect(tile?.gate_decision).toBe("deny");
    expect(tile?.action_types).toEqual(
      new Set(["remediate.first", "remediate.second"]),
    );
    expect(state.session_total).toBe(1);
    expect(state.gateCounts.deny).toBe(1);
  });

  test("marks only budgeted in-flight work as stuck", () => {
    let state = makeInitialState();
    state = applyEvent(
      state,
      stageEvent("route", { tier: "t2", latency_budget_ms: 5000 }),
    );
    const tile = state.tiles.find((candidate) => candidate?.event_id === "evt-live-1");
    expect(tile).not.toBeNull();
    expect(tile && isTileStuck(tile, tile.first_seen_at + 5001)).toBe(true);
    expect(tile && matchesFilter(tile, "control", tile.first_seen_at + 5001)).toBe(true);
    expect(tile && matchesFilter(tile, "source", tile.first_seen_at + 5001)).toBe(false);
    expect(tile && matchesFilter(tile, "stuck", tile.first_seen_at + 5001)).toBe(true);
  });

  test("does not guess stuck state without an authoritative budget", () => {
    let state = makeInitialState();
    state = applyEvent(state, stageEvent("route", { tier: "t2" }));
    const tile = state.tiles.find((candidate) => candidate?.event_id === "evt-live-1");
    expect(tile).not.toBeNull();
    expect(tile && isTileStuck(tile, tile.first_seen_at + 60_000)).toBe(false);
  });

  test("recycles completed approvals after the bounded Live retention window", () => {
    let state = makeInitialState();
    for (let index = 0; index < state.tiles.length; index += 1) {
      const event: LiveStageEvent = {
        ...stageEvent("audit", { gate_decision: "hil" }),
        event_id: `evt-hil-${index}`,
        correlation_id: `corr-hil-${index}`,
      };
      state = applyEvent(state, event);
    }

    const oldest = state.tiles.filter((tile) => tile !== null)
      .reduce((minimum, tile) => Math.min(minimum, tile.last_seen_at), Number.POSITIVE_INFINITY);
    expect(pickSlot(state, oldest + HIL_RETENTION_MS + 1)).toBeGreaterThanOrEqual(0);
  });

  test("does not recycle the tile selected for detail inspection", () => {
    let state = makeInitialState();
    for (let index = 0; index < state.tiles.length; index += 1) {
      state = applyEvent(state, {
        ...stageEvent("audit", { decision: "auto", outcome: "executed" }),
        event_id: `evt-complete-${index}`,
        correlation_id: `corr-complete-${index}`,
      });
    }
    const selected = state.tiles.find((tile) => tile !== null);
    expect(selected).not.toBeNull();
    state = { ...state, selectedEventId: selected?.event_id ?? null };

    expect(pickSlot(state, Date.now() + HIL_RETENTION_MS)).not.toBe(
      state.eventIdToSlot.get(selected?.event_id ?? ""),
    );
  });

  test("maps all 15 Pantheon agents in AGENT_ROLE and filters by t0/t1/t2 tier", async () => {
    const { AGENT_ROLE } = await import("./live.model");
    expect(Object.keys(AGENT_ROLE)).toHaveLength(15);
    expect(AGENT_ROLE.Mimir).toBe("Rule Steward");
    expect(AGENT_ROLE.Norns).toBe("Pattern Learner");
    expect(AGENT_ROLE.Muninn).toBe("Context Memory");
    expect(AGENT_ROLE.Njord).toBe("Cost Advisor");
    expect(AGENT_ROLE.Freyr).toBe("Capacity Advisor");
    expect(AGENT_ROLE.Loki).toBe("Chaos Verifier");

    let state = makeInitialState();
    state = applyEvent(
      state,
      stageEvent("verify", {
        tier: "t1",
        t1_outcome: "abstain",
        owner_agent: "Forseti",
      }),
    );
    state = applyEvent(
      state,
      stageEvent("verify", {
        t2_skipped: true,
        t2_skip_reason: "t2_no_candidate_rules",
      }),
    );
    const tile = state.tiles.find((candidate) => candidate?.event_id === "evt-live-1");
    expect(tile?.tier).toBe("t1");
    expect(tile?.t1_outcome).toBe("abstain");
    expect(tile?.t2_skipped).toBe(true);
    expect(tile?.t2_skip_reason).toBe("t2_no_candidate_rules");
    expect(tile && matchesFilter(tile, "t1")).toBe(true);
    expect(tile && matchesFilter(tile, "t2")).toBe(false);

    const { summarizeTierAttempts } = await import("./live.model");
    expect(summarizeTierAttempts(state.tiles)).toEqual({
      t1Evaluated: 1,
      t1Reused: 0,
      t2Evaluated: 0,
      t2Proposed: 0,
      t2Skipped: 1,
    });
  });
});
