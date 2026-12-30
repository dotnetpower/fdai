// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import {
  derivePlanProgress,
  formatElapsedDuration,
  orderedTargetComponents,
  reportOutcomeLabel,
} from "./plan-progress";

const FUTURE = "2099-01-01T00:00:00Z";

describe("plan-progress rollout stepper and auto-poll derivation", () => {
  it("enables auto-poll and marks step 2 active while waiting for agent pickup", () => {
    const view = derivePlanProgress(
      {
        status: "open",
        expires_at: FUTURE,
        target_release_id: "0.5.6",
        events: [{ kind: "ISSUED", recorded_at: "2026-12-16T04:00:00Z" }],
        reports: [],
      },
      Date.parse("2026-12-16T04:00:25Z"),
      "ko",
    );
    expect(view.phase).toBe("waiting_agent");
    expect(view.shouldAutoPoll).toBe(true);
    expect(view.elapsedLabel).toBe("25초");
    expect(view.steps.map((s) => s.state)).toEqual(["done", "active", "pending", "pending"]);
  });

  it("enables auto-poll and marks step 3 active during apply-started", () => {
    const view = derivePlanProgress(
      {
        status: "open",
        expires_at: FUTURE,
        target_release_id: "0.5.6",
        events: [{ kind: "ISSUED", recorded_at: "2026-12-16T04:17:45Z" }],
        reports: [
          {
            plan_id: "plan-1",
            attempt: 1,
            outcome: "apply-started",
            reason_code: "apply_started",
            exact_plan_digest: "abc",
            summary: "applying",
            reported_at: "2026-12-16T04:17:55Z",
            received_at: "2026-12-16T04:17:55Z",
          },
        ],
      },
      Date.parse("2026-12-16T04:20:05Z"),
      "en",
    );
    expect(view.phase).toBe("applying");
    expect(view.shouldAutoPoll).toBe(true);
    expect(view.elapsedLabel).toBe("2m 10s");
    expect(view.steps.map((s) => s.state)).toEqual(["done", "done", "active", "pending"]);
  });

  it("stops auto-poll on applied and rolled-back terminal reports", () => {
    const applied = derivePlanProgress(
      {
        status: "open",
        expires_at: FUTURE,
        target_release_id: "0.5.6",
        events: [{ kind: "ISSUED", recorded_at: "2026-12-16T04:17:45Z" }],
        reports: [
          {
            plan_id: "plan-1",
            attempt: 1,
            outcome: "apply-started",
            reason_code: "apply_started",
            exact_plan_digest: "abc",
            summary: "started",
            reported_at: "2026-12-16T04:17:55Z",
            received_at: "2026-12-16T04:17:55Z",
          },
          {
            plan_id: "plan-1",
            attempt: 2,
            outcome: "applied",
            reason_code: "verified",
            exact_plan_digest: "abc",
            summary: "verified",
            reported_at: "2026-12-16T04:19:55Z",
            received_at: "2026-12-16T04:19:55Z",
          },
        ],
      },
      Date.parse("2026-12-16T04:25:00Z"),
      "ko",
    );
    expect(applied.phase).toBe("applied");
    expect(applied.shouldAutoPoll).toBe(false);
    expect(applied.elapsedLabel).toBe("2분 0초");
    expect(applied.steps.every((s) => s.state === "done")).toBe(true);

    const rolledBack = derivePlanProgress(
      {
        status: "superseded",
        expires_at: FUTURE,
        target_release_id: "0.5.5",
        events: [{ kind: "ISSUED", recorded_at: "2026-12-16T04:17:45Z" }],
        reports: [
          {
            plan_id: "plan-2",
            attempt: 1,
            outcome: "apply-started",
            reason_code: "apply_started",
            exact_plan_digest: "abc",
            summary: "started",
            reported_at: "2026-12-16T04:17:55Z",
            received_at: "2026-12-16T04:17:55Z",
          },
          {
            plan_id: "plan-2",
            attempt: 2,
            outcome: "rolled-back",
            reason_code: "health_check_failed_rolled_back",
            exact_plan_digest: "abc",
            summary: "rolled back",
            reported_at: "2026-12-16T04:24:03Z",
            received_at: "2026-12-16T04:24:03Z",
          },
        ],
      },
      Date.parse("2026-12-16T04:25:00Z"),
      "ko",
    );
    expect(rolledBack.phase).toBe("rolled_back");
    expect(rolledBack.shouldAutoPoll).toBe(false);
    expect(rolledBack.steps.map((s) => s.state)).toEqual(["done", "done", "failed", "failed"]);
  });

  it("orders target workload images in Core -> Operator -> Console sequence", () => {
    const ordered = orderedTargetComponents({
      "console-v1": "sha256:3333333333333333333333333333333333333333333333333333333333333333",
      "operator-service": "sha256:2222222222222222222222222222222222222222222222222222222222222222",
      "core-control-plane": "sha256:1111111111111111111111111111111111111111111111111111111111111111",
    });
    expect(ordered.map((c) => c.component)).toEqual([
      "core-control-plane",
      "operator-service",
      "console-v1",
    ]);
    expect(ordered[0]!.shortDigest).toBe("sha256:111111111111…");
    expect(formatElapsedDuration(3665_000, "en")).toBe("1h 1m 5s");
    expect(reportOutcomeLabel("rolled-back", "ko")).toBe("자동 롤백 완료");
  });
});
