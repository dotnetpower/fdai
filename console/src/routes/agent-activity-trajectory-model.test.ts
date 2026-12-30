// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, test } from "vitest";
import type { AuditItem } from "../types";
import { agentOf } from "./agent-activity-semantics";
import {
  buildAgentTrajectories,
  filterAgentTrajectories,
  formatOutcomeLabel,
  groupTrajectoriesForDisplay,
  mergeLiveEventsIntoAuditItems,
  outcomeTone,
  presentReasonLabel,
  presentResourceTypeLabel,
  presentStepSummary,
  presentTrajectoryTitle,
  stabilizeTrajectorySelection,
  stepCategory,
  trajectoryCardUpdateKey,
  trajectoryGroupKey,
  trajectoryPhases,
  trajectoryScale,
  trajectorySubtitle,
  trajectoryTitle,
  uncorrelatedAuditCount,
  visibleGroupOccurrences,
} from "./agent-activity-trajectory-model";

function item(
  seq: number,
  actor: string,
  actionKind: string,
  recordedAt: string,
  entry: Record<string, unknown> = {},
  correlation: string | null = "corr-change",
): AuditItem {
  return {
    seq,
    event_id: `event-${seq}`,
    correlation_id: correlation,
    actor,
    action_kind: actionKind,
    mode: "shadow",
    entry,
    entry_hash: `hash-${seq}`,
    previous_hash: `hash-${seq - 1}`,
    recorded_at: recordedAt,
  };
}

const CHANGE = [
  item(4, "Var", "hil.requested", "2026-07-15T10:04:00Z", { outcome: "hil_pending", summary: "Approval requested" }),
  item(1, "Huginn", "event.normalized", "2026-07-15T10:00:00.100Z", { summary: "Change normalized", duration_ms: 100 }),
  item(3, "Forseti", "risk_gate.evaluated", "2026-07-15T10:00:02Z", {
    outcome: "hil",
    tier: "t1",
    summary: "Risk class high",
    conversation: [{ from: "Forseti", to: "Var", text: "Approval required." }],
  }),
  item(2, "Heimdall", "inventory.current_state.read", "2026-07-15T10:00:01Z", {
    started_at: "2026-07-15T10:00:00.400Z",
    outputs: { records: "3", stale: "metrics" },
  }),
];

describe("agent trajectory projection", () => {
  test("groups correlated audit steps in recorded order and keeps uncorrelated rows out", () => {
    const rows = [...CHANGE, item(9, "Saga", "audit.record", "2026-07-15T10:05:00Z", {}, null)];
    const [trajectory, ...rest] = buildAgentTrajectories(rows, agentOf);

    expect(rest).toEqual([]);
    expect(trajectory!.correlationId).toBe("corr-change");
    expect(trajectory!.steps.map((step) => step.seq)).toEqual([1, 2, 3, 4]);
    expect(trajectory!.agents).toEqual(["Huginn", "Heimdall", "Forseti", "Var"]);
    expect(trajectory!.handoffs).toBe(3);
    expect(trajectory!.title).toBe("Change normalized");
    expect(uncorrelatedAuditCount(rows)).toBe(1);
  });

  test("titles a trajectory with prose before a readable machine value", () => {
    const machine = buildAgentTrajectories([
      item(1, "fdai.observer", "observation-campaign.source-transition", "2026-07-15T10:00:00Z", {}, "corr-a"),
      item(2, "fdai.observer", "observer.refresh", "2026-07-15T10:00:01Z", { summary: "current_evidence" }, "corr-b"),
    ], agentOf);
    expect(machine.map((value) => value.title).sort()).toEqual([
      "Current evidence",
      "Observation campaign \u00b7 source transition",
    ]);
    const [prose] = buildAgentTrajectories(CHANGE, agentOf);
    expect(trajectoryTitle(prose!.steps)).toBe("Change normalized");
  });

  test("uses recorded timing without inventing durations", () => {
    const [trajectory] = buildAgentTrajectories(CHANGE, agentOf);
    const [intake, read, risk] = trajectory!.steps;

    expect(intake!.durationMs).toBe(100);
    expect(intake!.endMs - intake!.startMs).toBe(100);
    expect(read!.durationMs).toBe(600);
    expect(read!.outputs).toEqual([["records", "3"], ["stale", "metrics"]]);
    expect(risk!.durationMs).toBeNull();
    expect(risk!.startMs).toBe(risk!.endMs);
    expect(risk!.tier).toBe("T1");
  });

  test("reports the latest recorded outcome without asserting completion", () => {
    const [trajectory] = buildAgentTrajectories(CHANGE, agentOf);

    expect(trajectory!.latestOutcome).toBe("hil_pending");
    expect(trajectory!.tone).toBe("attention");
    expect(trajectory!.flaggedSteps).toBe(2);
    expect(buildAgentTrajectories([item(1, "Huginn", "event.normalized", "2026-07-15T10:00:00Z")], agentOf)[0]!
      .latestOutcome).toBeNull();
  });

  test("leaves phases without records unrecorded instead of skipped", () => {
    const [trajectory] = buildAgentTrajectories(CHANGE, agentOf);

    expect(trajectoryPhases(trajectory!)).toEqual([
      { id: "intake", state: "recorded", steps: 1 },
      { id: "evidence", state: "recorded", steps: 1 },
      { id: "judgment", state: "attention", steps: 1 },
      { id: "authorization", state: "attention", steps: 1 },
      { id: "execution", state: "unrecorded", steps: 0 },
      { id: "outcome", state: "unrecorded", steps: 0 },
    ]);
  });

  test("classifies steps from recorded action fields only", () => {
    expect(stepCategory(item(1, "Huginn", "event.normalized", "2026-07-15T10:00:00Z"))).toBe("intake");
    expect(stepCategory(item(2, "fdai.core", "control_loop.decided", "2026-07-15T10:00:00Z", { stage: "trust_router" })))
      .toBe("decision");
    expect(stepCategory(item(3, "Thor", "action.dispatch", "2026-07-15T10:00:00Z"))).toBe("action");
    expect(stepCategory(item(4, "Vidar", "rollback.completed", "2026-07-15T10:00:00Z"))).toBe("recovery");
    expect(stepCategory(item(5, "Heimdall", "effect.verified", "2026-07-15T10:00:00Z"))).toBe("verification");
    expect(stepCategory(item(6, "Odin", "custom.note", "2026-07-15T10:00:00Z"))).toBe("activity");
  });

  test("maps outcome tone only from recorded outcome text", () => {
    expect(outcomeTone("failed")).toBe("bad");
    expect(outcomeTone("timed_out")).toBe("bad");
    expect(outcomeTone("hil_pending")).toBe("attention");
    expect(outcomeTone("degraded")).toBe("attention");
    expect(outcomeTone("verified")).toBe("good");
    expect(outcomeTone("compliant")).toBe("good");
    expect(outcomeTone("recorded")).toBe("neutral");
    expect(outcomeTone(null, null)).toBe("neutral");
  });

  test("extracts nested payload summaries, outcomes, and resources and prioritizes multi-step trajectories", () => {
    const mirror = item(10, "Saga", "audit.record", "2026-07-15T10:10:00Z", {
      principal: "Saga",
      topic: "object.audit-entry",
      payload_digest: "sha256:one",
      payload: {
        kind: "normalized_ingress_retention",
        event_type: "inventory.resource_observed",
        resource_id: "scope-1/resource-group/rg-1/providers/microsoft.compute/virtualmachines/vm-alpha",
        judgment_state: "retained_for_replay",
      },
    }, "inventory-snapshot:alpha");
    const analyzer = [
      item(11, "Forseti", "control_loop.compliant", "2026-07-15T10:05:00Z", {
        reason: "no_rule_denied",
        resource_type: "compute.vm-scale-set",
      }, "analyzer:one"),
      item(12, "Heimdall", "measurement.control_loop.v1", "2026-07-15T10:05:01Z", {
        event_type: "analyzer.host_cpu.observed",
        resource_type: "compute.vm-scale-set",
        terminal_outcome: "compliant",
        tier: "t0",
      }, "analyzer:one"),
    ];
    const trajectories = buildAgentTrajectories([mirror, ...analyzer], agentOf);

    expect(trajectories.map((entry) => entry.correlationId)).toEqual([
      "analyzer:one",
      "inventory-snapshot:alpha",
    ]);
    expect(trajectories[0]!.title).toBe("No rule denied \u00b7 compute.vm-scale-set");
    expect(trajectories[0]!.latestOutcome).toBe("compliant");
    expect(trajectories[0]!.tone).toBe("good");
    expect(trajectorySubtitle(trajectories[0]!, "en")).toContain("Policy compliance evaluation");
    expect(trajectorySubtitle(trajectories[0]!, "ko")).toContain("가상 머신 확장 집합(VMSS)");
    expect(presentTrajectoryTitle(trajectories[0]!, "ko")).toBe(
      "가상 머신 확장 집합(VMSS) 호스트 CPU 메트릭 점검 - 이상 및 규칙 위반 없음",
    );
    expect(presentTrajectoryTitle(trajectories[0]!, "en")).toBe(
      "VM Scale Set (VMSS) host CPU metric check - compliant",
    );
    expect(trajectories[1]!.title).toBe("Inventory \u00b7 resource observed \u00b7 vm-alpha");
    expect(trajectories[1]!.latestOutcome).toBe("retained_for_replay");
    expect(presentTrajectoryTitle(trajectories[1]!, "ko")).toBe(
      "가상 머신(VM) (vm-alpha) 인벤토리 관측 상태 감사 보존",
    );
    expect(presentTrajectoryTitle(trajectories[1]!, "en")).toBe(
      "Virtual Machine (VM) (vm-alpha) inventory observation retained in audit",
    );
    expect(formatOutcomeLabel("hil_pending", "en")).toBe("Awaiting Approval (HIL)");
    expect(formatOutcomeLabel("hil_pending", "ko")).toBe("운영자 승인 대기 (HIL)");
    expect(formatOutcomeLabel("retained_for_replay", "en")).toBe("Audit Retained");
    expect(formatOutcomeLabel("retained_for_replay", "ko")).toBe("감사 보존됨");
  });

  test("synthesizes bilingual problem-oriented titles and step summaries for RCA, HIL, and abstain flows", () => {
    const rcaFlow = buildAgentTrajectories([
      item(21, "Forseti", "rca.hypothesis", "2026-07-15T10:20:00Z", {
        rule_id: "compute.vm.environment-tag.required",
        rca_outcome: "grounded",
        rca_reason: "grounded",
        rca_remediation_ref: "remediate.tag-add",
        rca_impact: [{
          evidence_ref: "finding:compute.vm.environment-tag.required::1.0.0::scope-1/resource-group/rg-1/providers/microsoft.compute/virtualmachines/vm-prod-01::evt-21",
        }],
      }, "corr-rca"),
      item(22, "Var", "hil.requested", "2026-07-15T10:20:01Z", {
        rule_id: "compute.vm.environment-tag.required",
        action_type: "remediate.tag-add",
      }, "corr-rca"),
    ], agentOf)[0]!;

    expect(presentTrajectoryTitle(rcaFlow, "ko")).toBe(
      "가상 머신(VM) 환경(environment) 필수 태그 누락 점검 (vm-prod-01) - 필수 거버넌스 태그 추가 승인 대기",
    );
    expect(presentTrajectoryTitle(rcaFlow, "en")).toBe(
      "Virtual Machine required environment tag check (vm-prod-01) - awaiting approval (Add required governance tag)",
    );
    expect(presentStepSummary(rcaFlow.steps[0]!, "ko")).toContain("필수 거버넌스 태그 추가 조치 권장 사항");
    expect(presentStepSummary(rcaFlow.steps[1]!, "en")).toContain("Created human approval (HIL) request");
    expect(presentReasonLabel("inventory_baseline_no_rule_match", "ko")).toBe(
      "해당 리소스 유형에 적용할 정책 규칙 없음",
    );
    expect(presentResourceTypeLabel("authorization.role-assignment", "ko")).toBe("IAM 역할 할당");
  });

  test("filters by participating agent, conversation recipient, and recorded text", () => {
    const trajectories = buildAgentTrajectories([
      ...CHANGE,
      item(20, "Njord", "cost.advisory", "2026-07-15T09:00:00Z", { summary: "Advisory" }, "corr-cost"),
    ], agentOf);

    expect(filterAgentTrajectories(trajectories, "Var", "").map((value) => value.correlationId))
      .toEqual(["corr-change"]);
    expect(filterAgentTrajectories(trajectories, null, "advisory").map((value) => value.correlationId))
      .toEqual(["corr-cost"]);
    expect(filterAgentTrajectories(trajectories, null, "approval required").map((value) => value.correlationId))
      .toEqual(["corr-change"]);
    expect(filterAgentTrajectories(trajectories, "Thor", "")).toEqual([]);
  });

  test("compresses long idle gaps while keeping recorded work linear", () => {
    const [trajectory] = buildAgentTrajectories(CHANGE, agentOf);
    const scale = trajectoryScale(trajectory!);

    expect(scale.breaks).toHaveLength(1);
    expect(scale.breaks[0]!.realMs).toBe(238_000);
    expect(scale.x(trajectory!.startMs)).toBe(0);
    expect(scale.x(trajectory!.endMs)).toBe(100);
    expect(scale.x(Date.parse("2026-07-15T10:00:02Z"))).toBeGreaterThan(50);
  });

  test("collapses repeated periodic step pairs, groups duplicate trajectory titles, and merges live SSE events", () => {
    const repeatedItems = [
      item(1, "Forseti", "change.evaluated", "2026-07-15T10:00:00Z", {
        tier: "T0",
        outcome: "clean",
        rule_id: "compute.vm-scale-set.zone-redundancy",
        resource_type: "compute.vm-scale-set",
      }, "analyzer:vmss-1"),
      item(2, "Heimdall", "change.evaluated.clean", "2026-07-15T10:00:01Z", {
        tier: "T0",
        outcome: "clean",
        rule_id: "compute.vm-scale-set.zone-redundancy",
        resource_type: "compute.vm-scale-set",
      }, "analyzer:vmss-1"),
      item(3, "Forseti", "change.evaluated", "2026-07-15T10:01:00Z", {
        tier: "T0",
        outcome: "clean",
        rule_id: "compute.vm-scale-set.zone-redundancy",
        resource_type: "compute.vm-scale-set",
      }, "analyzer:vmss-1"),
      item(4, "Heimdall", "change.evaluated.clean", "2026-07-15T10:01:01Z", {
        tier: "T0",
        outcome: "clean",
        rule_id: "compute.vm-scale-set.zone-redundancy",
        resource_type: "compute.vm-scale-set",
      }, "analyzer:vmss-1"),
      item(5, "Forseti", "change.evaluated", "2026-07-15T09:50:00Z", {
        tier: "T0",
        outcome: "clean",
        rule_id: "compute.vm-scale-set.zone-redundancy",
        resource_type: "compute.vm-scale-set",
      }, "analyzer:vmss-2"),
    ];

    const merged = mergeLiveEventsIntoAuditItems(repeatedItems, [
      {
        sequence: 901,
        kind: "agent.operational-activity",
        ts: "2026-07-15T10:05:00Z",
        agent: "Var",
        agents: ["Var"],
        state: null,
        source: "runtime-observed",
        activityId: "act-901",
        operationalKind: null,
        observationDomain: null,
        correlationId: "corr-live-1",
        summary: "Approval expired",
        detail: "HIL request expired before approval",
        eventType: "hil.timeout",
        resourceType: "resource-group",
        resourceRef: "/subscriptions/sub-1/resourceGroups/rg-prod",
        activityPhase: "failed",
      },
    ]);

    const trajectories = buildAgentTrajectories(merged, agentOf);
    const vmssPrimary = trajectories.find((t) => t.correlationId === "analyzer:vmss-1")!;
    expect(vmssPrimary.steps).toHaveLength(2);
    expect(vmssPrimary.steps[0]?.repeatCount).toBe(2);
    expect(vmssPrimary.steps[1]?.repeatCount).toBe(2);

    const groups = groupTrajectoriesForDisplay(trajectories, "analyzer:vmss-2");
    expect(groups).toHaveLength(2);
    const vmssGroup = groups.find((g) => g.members.length === 2)!;
    expect(vmssGroup.primary.correlationId).toBe("analyzer:vmss-2");
  });

  test("keeps the selected trajectory body stable when newer or same-correlation activities arrive", () => {
    const initialItems = [
      item(1, "Huginn", "event.normalized", "2026-07-15T10:00:00Z", {
        summary: "Initial change normalized",
      }, "corr-initial"),
      item(2, "Forseti", "risk_gate.evaluated", "2026-07-15T10:00:02Z", {
        outcome: "hil_pending",
        summary: "Approval required",
      }, "corr-initial"),
      item(3, "Heimdall", "read.graph-queried", "2026-07-15T09:55:00Z", {
        summary: "Graph query finished",
        outcome: "completed",
      }, "corr-older"),
    ];
    const initialTrajectories = buildAgentTrajectories(initialItems, agentOf);

    const firstRender = stabilizeTrajectorySelection(
      initialTrajectories,
      null,
      "\0\0",
      null,
      "en",
    );
    expect(firstRender.current?.correlationId).toBe("corr-initial");
    expect(firstRender.pinned?.correlationId).toBe("corr-initial");
    const pinnedSnapshot = firstRender.current!;
    const pinnedMembers = firstRender.currentGroupMembers;

    const updatedItems = [
      item(10, "Thor", "action.dispatch", "2026-07-15T10:05:00Z", {
        summary: "Brand new multi-step activity",
        outcome: "completed",
      }, "corr-brand-new"),
      item(11, "Heimdall", "effect.verified", "2026-07-15T10:05:02Z", {
        summary: "Effect verified",
        outcome: "verified",
      }, "corr-brand-new"),
      item(12, "Var", "hil.timeout", "2026-07-15T10:04:00Z", {
        summary: "Approval window expired",
        outcome: "timed_out",
      }, "corr-initial"),
      ...initialItems,
    ];
    const nextTrajectories = buildAgentTrajectories(updatedItems, agentOf);
    expect(nextTrajectories[0]?.correlationId).toBe("corr-brand-new");

    const secondRender = stabilizeTrajectorySelection(
      nextTrajectories,
      firstRender.current!.correlationId,
      "\0\0",
      firstRender.pinned,
      "en",
    );
    expect(secondRender.current).toBe(pinnedSnapshot);
    expect(secondRender.current?.steps).toHaveLength(2);
    expect(secondRender.current?.latestOutcome).toBe("hil_pending");
    expect(secondRender.currentGroupMembers).toBe(pinnedMembers);
    expect(secondRender.grouped.map((g) => g.primary.correlationId)).toContain("corr-brand-new");
    expect(secondRender.grouped.map((g) => g.primary.correlationId)).toContain("corr-initial");

    const evictedTrajectories = nextTrajectories.filter(
      (trajectory) => trajectory.correlationId !== "corr-initial",
    );
    const afterEviction = stabilizeTrajectorySelection(
      evictedTrajectories,
      "corr-initial",
      "\0\0",
      secondRender.pinned,
      "en",
    );
    expect(afterEviction.current).toBe(pinnedSnapshot);
    expect(afterEviction.grouped.map((g) => g.primary.correlationId)).toContain("corr-initial");

    const filteredOut = stabilizeTrajectorySelection(
      nextTrajectories.filter((trajectory) => trajectory.correlationId === "corr-older"),
      "corr-initial",
      "Heimdall\0graph\0",
      afterEviction.pinned,
      "en",
    );
    expect(filteredOut.current?.correlationId).toBe("corr-older");
    expect(filteredOut.pinned?.correlationId).toBe("corr-older");
  });

  test("ignores transient non-terminal agent.state frames and deduplicates live steps against durable audit", () => {
    const durable = [
      item(1, "fdai.core.control_loop", "risk_gate.evaluated", "2026-07-15T10:00:02.005Z", {
        outcome: "hil",
        summary: "Risk class high",
        conversation: [{ from: "Forseti", to: "Var", text: "Approval required." }],
      }, "corr-dedup"),
    ];
    const merged = mergeLiveEventsIntoAuditItems(durable, [
      {
        sequence: 1,
        kind: "agent.state",
        ts: "2026-07-15T10:00:01Z",
        agent: "Forseti",
        agents: ["Forseti"],
        state: "deciding",
        source: "runtime-observed",
        activityId: null,
        operationalKind: null,
        observationDomain: null,
        correlationId: "corr-ephemeral-stage",
        summary: "gate running",
        detail: "gate running",
      },
      {
        sequence: 2,
        kind: "agent.operational-activity",
        ts: "2026-07-15T10:00:01.500Z",
        agent: "Huginn",
        agents: ["Huginn"],
        state: "collecting",
        source: "runtime-observed",
        activityId: "inventory.scan:attempt-1:started",
        operationalKind: "inventory.scan",
        observationDomain: null,
        correlationId: "corr-ephemeral-scan",
        summary: "inventory.scan - started",
        detail: "inventory-sync-job - started",
      },
      {
        sequence: 3,
        kind: "conversation.turn",
        ts: "2026-07-15T10:00:02.000Z",
        agent: "Forseti",
        agents: ["Forseti", "Var"],
        state: null,
        source: "runtime-observed",
        activityId: null,
        operationalKind: null,
        observationDomain: null,
        correlationId: "corr-dedup",
        summary: "Forseti to Var - handoff",
        detail: "Approval required.",
      },
      {
        sequence: 4,
        kind: "agent.operational-activity",
        ts: "2026-07-15T10:00:02.001Z",
        agent: "Forseti",
        agents: ["Forseti"],
        state: null,
        source: "runtime-observed",
        activityId: "act-4",
        operationalKind: null,
        observationDomain: null,
        correlationId: "corr-dedup",
        summary: "Risk class high",
        detail: "Risk class high",
        eventType: "risk_gate.evaluated",
        activityPhase: "completed",
      },
    ]);

    const trajectories = buildAgentTrajectories(merged, agentOf);
    expect(trajectories.map((t) => t.correlationId)).toEqual(["corr-dedup"]);
    expect(trajectories[0]?.steps).toHaveLength(1);
  });

  test("normalizes group keys across equivalent outcome codes and aggregate counts and keeps selected occurrence visible", () => {
    const items = [
      item(1, "Saga", "audit.record", "2026-07-15T10:00:00Z", {
        payload: { aggregate_type: "forseti.no_rule_match", count: 1 },
      }, "agg-1"),
      item(2, "Saga", "audit.record", "2026-07-15T10:00:01Z", {
        payload: { aggregate_type: "forseti.no_rule_match", count: 5 },
      }, "agg-2"),
      item(3, "Forseti", "risk_gate.evaluated", "2026-07-15T10:00:02Z", {
        rule_id: "compute.vm.environment-tag.required",
        outcome: "hil",
      }, "hil-1"),
      item(4, "Var", "hil.requested", "2026-07-15T10:00:03Z", {
        rule_id: "compute.vm.environment-tag.required",
        outcome: "hil_pending",
      }, "hil-2"),
    ];
    const trajectories = buildAgentTrajectories(items, agentOf);
    expect(trajectoryGroupKey(trajectories.find((t) => t.correlationId === "agg-1")!, "ko"))
      .toBe(trajectoryGroupKey(trajectories.find((t) => t.correlationId === "agg-2")!, "ko"));
    expect(trajectoryGroupKey(trajectories.find((t) => t.correlationId === "hil-1")!, "ko"))
      .toBe(trajectoryGroupKey(trajectories.find((t) => t.correlationId === "hil-2")!, "ko"));

    const groups = groupTrajectoriesForDisplay(trajectories, null, "ko");
    expect(groups).toHaveLength(2);

    const mirrorVmA = item(5, "Saga", "audit.record", "2026-07-15T10:00:04Z", {
      payload: {
        kind: "normalized_ingress_retention",
        event_type: "inventory.resource_observed",
        resource_id: "scope-1/resource-group/rg-1/providers/microsoft.compute/virtualmachines/vm-alpha",
        judgment_state: "retained_for_replay",
      },
    }, "inventory-snapshot:vm-alpha");
    const mirrorVmB = item(6, "Saga", "audit.record", "2026-07-15T10:00:05Z", {
      payload: {
        kind: "normalized_ingress_retention",
        event_type: "inventory.resource_observed",
        resource_id: "scope-1/resource-group/rg-1/providers/microsoft.compute/virtualmachines/vm-beta",
        judgment_state: "retained_for_replay",
      },
    }, "inventory-snapshot:vm-beta");
    const mirrorTrajectories = buildAgentTrajectories([mirrorVmA, mirrorVmB], agentOf);
    expect(trajectoryGroupKey(mirrorTrajectories[0]!, "ko"))
      .toBe(trajectoryGroupKey(mirrorTrajectories[1]!, "ko"));

    const hilPrimary = groups.find((g) => g.primary.correlationId.startsWith("hil-"))!.primary;
    const cardKeyA = trajectoryCardUpdateKey(hilPrimary, 2, "ko");
    const cardKeyB = trajectoryCardUpdateKey(
      { ...hilPrimary, startMs: 0, endMs: 999_999 },
      2,
      "ko",
    );
    expect(cardKeyA).toBe(cardKeyB);

    const manyMembers = Array.from({ length: 15 }, (_, idx) => ({
      ...groups[0]!.primary,
      correlationId: `member-${idx + 1}`,
    }));
    const visible = visibleGroupOccurrences(manyMembers, "member-15", 12);
    expect(visible).toHaveLength(12);
    expect(visible.at(-1)?.member.correlationId).toBe("member-15");
    expect(visible.at(-1)?.index).toBe(15);
  });
});
