// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { existsSync, readFileSync } from "node:fs";
import { describe, expect, test } from "vitest";
import { decodeAgentOperationalActivity } from "../agent-operational-activity";
import {
  decodeAuditPage,
  decodeHilQueuePage,
  decodeIncidentPage,
  decodeRcaView,
} from "../api-operations";
import { decodeAutomationBlueprints } from "./automation-blueprints";
import {
  decodeBackgroundTaskDetail,
  decodeBackgroundTaskPage,
  decodeBackgroundTaskProgress,
} from "./background-tasks.model";
import { decodeConfigurationBaselines } from "./configuration-baselines";
import { decodeConversationDelivery } from "./conversation-delivery";
import { decodeDetectionReadiness } from "./detection-readiness";
import { decodeOnboarding } from "./onboarding";
import {
  OPERATIONS_SAMPLE_CONTINUATIONS,
  OPERATIONS_SAMPLE_LIVE_EVENTS,
  OPERATIONS_SAMPLE_LIVE_EVENTS_PER_LOOP,
  OPERATIONS_SAMPLE_LIVE_HISTORY_COUNT,
  OPERATIONS_SAMPLE_LIVE_LOOP_INTERVAL_MS,
  OPERATIONS_SAMPLE_TIER_COHORT,
  OPERATIONS_SAMPLE_PROVISION_EVENTS,
  sampleLiveStageDelay,
  sampleLivePreviewEvents,
  OPERATIONS_SAMPLE_LIVE_VISIBLE_COUNT,
  sampleLiveObservations,
  sampleLiveEvents,
  operationsSampleResponse,
} from "./operations.sample";
import { decodeProcessJournal, decodeProcessList } from "./processes.model";
import { decodeSchedulerRunPage } from "./scheduler-runs.model";
import { decodeWorkflowApps } from "./workflow-apps.model";
import { LIVE_SAMPLE_STORIES, liveSampleStory } from "./operations.sample-live-stories";
import { decodeTraceResponse } from "./rule-trace";

function response(path: string, query = ""): unknown {
  const value = operationsSampleResponse(path, new URLSearchParams(query));
  expect(value).not.toBeUndefined();
  return value;
}

test("Live comparison stories retain declared resource and action types", () => {
  const vocabulary = readFileSync(
    new URL("../../../rule-catalog/vocabulary/resource-types.yaml", import.meta.url), "utf8",
  );
  const resources = new Set([...vocabulary.matchAll(/^\s+- id: ([\w.-]+)$/gm)].map(match => match[1]));
  expect(LIVE_SAMPLE_STORIES).toHaveLength(12);
  for (const story of LIVE_SAMPLE_STORIES) {
    expect(resources.has(story.resourceType), story.resourceType).toBe(true);
    expect(existsSync(new URL(
      `../../../rule-catalog/action-types/${story.actionType}.yaml`, import.meta.url,
    )), story.actionType).toBe(true);
    expect(liveSampleStory(story.rule)).toBe(story);
  }
  expect(liveSampleStory("runtime-observed-rule")).toBeUndefined();
  const preview = sampleLivePreviewEvents();
  expect(new Set(preview.map(event => event.event_id)).size).toBe(3);
  const vmStart = preview.filter(event => event.event_id === "sample-event-001");
  expect(vmStart.map(event => event.stage)).toEqual([
    "ingest",
    "route",
    "verify",
    "gate",
    "execute",
    "audit",
  ]);
  expect(vmStart.at(-1)?.detail).toMatchObject({
    approval_status: "approved",
    provider_status: "accepted",
    observation_status: "verified",
    reconciliation_status: "effect_verified",
    recovery_status: "not_required",
    outcome: "effect_verified",
  });
  expect(new Set(preview.flatMap(event =>
    event.detail?.["decision"] ? [event.detail["decision"]] : [],
  ))).toEqual(new Set(["hil", "deny", "abstain"]));
});

describe("Operations Sample registry", () => {
  test("provides valid list and evidence projections", () => {
    const incidents = decodeIncidentPage(response("/incidents", "status=all"));
    expect(incidents.items).toEqual(expect.arrayContaining([
      expect.objectContaining({
        correlation_id: "sample-correlation-001",
        target_ref: "sample-checkout-vm-01",
        status: "resolved",
      }),
      expect.objectContaining({
        correlation_id: "sample-correlation-002",
        target_ref: "sample-checkout-standby-vm-01",
        disposition: "awaiting_hil",
      }),
    ]));
    expect(incidents.metrics).toMatchObject({
      denominator: 2,
      cohorts: { agent_assisted: 1, pending: 1 },
    });
    expect(decodeHilQueuePage(response("/hil-queue")).items[0]).toMatchObject({
      correlation_id: "sample-correlation-002",
      incident_available: true,
      action_kind: "ops.start-vm",
      target_resource_ref: "sample-checkout-standby-vm-01",
    });
    const pendingAudit = decodeAuditPage(
      response("/audit", "correlation_id=sample-correlation-002"),
    );
    expect(pendingAudit.items).toHaveLength(3);
    expect(pendingAudit.items.every(
      (item) => item.correlation_id === "sample-correlation-002",
    )).toBe(true);
    const pendingTrace = decodeTraceResponse(
      response("/audit/sample-correlation-002/trace"),
      "sample-correlation-002",
    );
    expect(pendingTrace).toMatchObject({
      step_count: 3,
      terminal_stage: "approval",
      latest_decision: "hil",
      latest_outcome: "awaiting_hil",
      complete: true,
    });
    expect(decodeRcaView(response("/rca", "correlation=sample-correlation-002")))
      .toMatchObject({
        correlation_id: "sample-correlation-002",
        incident_id: "sample-incident-2",
        hypotheses: [],
        response: null,
      });
    const onboarding = decodeOnboarding(response("/onboarding"));
    expect(onboarding).toMatchObject({
      blocked: true,
      present_resource_count: 5,
      present_role_count: 0,
    });
    expect(onboarding.missing_resources).toHaveLength(3);
    expect(onboarding.missing_role_assignments).toHaveLength(2);
    const detection = decodeDetectionReadiness(response("/detection-coverage"));
    expect(detection.targets).toHaveLength(1);
    expect(detection.analyzer_run).toMatchObject({
      targets: 5,
      candidate_count: 7,
      held_count: 2,
      source_complete: true,
    });
    expect(detection.analyzer_coverage).toMatchObject({
      status: "available",
      candidate_count: 7,
      evaluated_count: 4,
      held_count: 2,
      finding_count: 1,
    });
    expect(
      detection.analyzer_coverage.status === "available"
        ? detection.analyzer_coverage.resources
        : [],
    ).toHaveLength(5);
    expect(detection.lifecycle.targets).toHaveLength(2);
    expect(detection.pod_lifecycle.targets).toHaveLength(2);
    expect(decodeConfigurationBaselines(response("/configuration-baselines")).baseline.version)
      .toBe("sample-v3");
    expect(decodeProcessList(response("/views/process")).items).toHaveLength(3);
    expect(decodeProcessJournal(response("/views/process/sample-process-1/events")).events)
      .toHaveLength(4);
    expect(decodeWorkflowApps(response("/views/workflow-apps")).items).toHaveLength(1);
    expect(decodeSchedulerRunPage(
      response("/scheduler-runs", "task_id=inventory-reconciliation"),
    ).items).toHaveLength(2);
    expect(decodeBackgroundTaskPage(response("/background-tasks")).tasks).toHaveLength(1);
    expect(decodeBackgroundTaskDetail(response("/background-tasks/sample-task-1")).task_id)
      .toBe("sample-task-1");
    expect(decodeBackgroundTaskProgress(
      response("/background-tasks/sample-task-1/progress"),
    ).events).toHaveLength(2);
    expect(decodeAutomationBlueprints(response("/automation-blueprints")).count).toBe(1);
    expect(decodeConversationDelivery(response("/conversation-delivery")).delivery_count).toBe(48);
  });

  test("keeps direct-stream fixtures bounded and non-authoritative", () => {
    expect(OPERATIONS_SAMPLE_TIER_COHORT).toEqual({ total: 100, t0: 94, t1: 5, t2: 1 });
    expect(
      OPERATIONS_SAMPLE_TIER_COHORT.t0
      + OPERATIONS_SAMPLE_TIER_COHORT.t1
      + OPERATIONS_SAMPLE_TIER_COHORT.t2,
    ).toBe(OPERATIONS_SAMPLE_TIER_COHORT.total);
    const cohort = sampleLiveEvents(0, OPERATIONS_SAMPLE_TIER_COHORT.total)
      .filter((event) => event.stage === "audit");
    expect(Object.fromEntries(["t0", "t1", "t2"].map((tier) => [
      tier,
      cohort.filter((event) => event.detail?.["tier"] === tier).length,
    ]))).toEqual({
      t0: OPERATIONS_SAMPLE_TIER_COHORT.t0,
      t1: OPERATIONS_SAMPLE_TIER_COHORT.t1,
      t2: OPERATIONS_SAMPLE_TIER_COHORT.t2,
    });
    expect(OPERATIONS_SAMPLE_LIVE_EVENTS.length).toBeGreaterThan(720);
    const terminal = OPERATIONS_SAMPLE_LIVE_EVENTS.filter((event) => event.stage === "audit");
    expect(new Set(terminal.map((event) => event.event_id)).size)
      .toBe(OPERATIONS_SAMPLE_LIVE_HISTORY_COUNT);
    expect(terminal.filter((event) => event.detail?.["decision"] === "hil")).toHaveLength(3);
    expect(terminal.filter((event) => event.phase === "failed")).toHaveLength(4);
    expect(OPERATIONS_SAMPLE_LIVE_VISIBLE_COUNT).toBe(3);
    const sourceReads = sampleLiveObservations();
    expect(sourceReads).toHaveLength(3);
    expect(sourceReads.every(
      (activity) => decodeAgentOperationalActivity(activity) !== null,
    )).toBe(true);
    expect(sourceReads[2]).toMatchObject({
      kind: "inventory.scan",
      status: "degraded",
      freshness: "stale",
      result_count: 3_205,
      result_unit: "evidence-items",
      execution_authority: false,
    });
    expect(OPERATIONS_SAMPLE_LIVE_LOOP_INTERVAL_MS).toBe(1_000);
    expect(OPERATIONS_SAMPLE_LIVE_EVENTS_PER_LOOP).toBe(2);
    expect(sampleLiveStageDelay(0, 5, 6)).toBe(2_400);
    expect(sampleLiveStageDelay(1, 5, 6)).toBe(3_400);
    expect(sampleLiveStageDelay(2, 5, 6)).toBe(4_800);
    const dynamic = sampleLiveEvents(OPERATIONS_SAMPLE_LIVE_HISTORY_COUNT, 1);
    expect(new Set(dynamic.map((event) => event.event_id)).size).toBe(1);
    expect(dynamic.map((event) => event.stage)).toEqual([
      "ingest",
      "route",
      "verify",
      "gate",
      "execute",
      "audit",
    ]);
    expect(dynamic.map((event) => event.detail?.["producer_principal"])).toEqual([
      "Huginn",
      "Odin",
      "Heimdall",
      "Forseti",
      "Thor",
      "Saga",
    ]);
    expect(dynamic.filter((event) => event.detail?.["decision"] === "hil")).toHaveLength(0);
    expect(dynamic.every((event) => event.detail?.["target"] === "sample-checkout-vm-01"))
      .toBe(true);
    expect(dynamic.every((event) => event.detail?.["scope"] === "rg-checkout"))
      .toBe(true);
    expect(dynamic.every((event) => event.detail?.["risk"] === "low")).toBe(true);
    expect(OPERATIONS_SAMPLE_LIVE_EVENTS.some((event) => event.phase === "failed")).toBe(true);
    expect(OPERATIONS_SAMPLE_LIVE_EVENTS.every(
      (event) => event.source === "synthetic-dev",
    )).toBe(true);
    expect(OPERATIONS_SAMPLE_PROVISION_EVENTS).toHaveLength(1);
    expect(OPERATIONS_SAMPLE_PROVISION_EVENTS[0]?.ready).toBe(false);
    expect(OPERATIONS_SAMPLE_CONTINUATIONS).toHaveLength(1);
  });

  test("returns no fallback for unregistered paths", () => {
    expect(operationsSampleResponse("/detection-readiness", new URLSearchParams()))
      .toEqual(operationsSampleResponse("/detection-coverage", new URLSearchParams()));
    expect(operationsSampleResponse("/unknown", new URLSearchParams())).toBeUndefined();
  });
});
