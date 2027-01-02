// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import type { Evaluation } from "./api";
import { waitingRelease } from "./update-policy";

const of = (...checks: [string, ...string[]][]): Evaluation => ({
  outcome: "waiting", target_release_id: null, plan_id: null, evaluated_at: "2026-10-01T00:00:00Z",
  checks: checks.map(([release_id, ...codes]) => ({
    release_id, blocks: codes.map((reason_code) => ({ reason_code, details: [] })),
  })),
});

describe("the release that waits for an approval", () => {
  it("is the newest one that nothing else keeps out", () => {
    const approval = "operator_approval_required";
    expect(waitingRelease(of(["1.3.0", "release_recalled", approval], ["1.2.0", approval], ["1.1.0", approval]))).toEqual({ release: "1.2.0", waitsFor: "approval" });
  });
  it("is none when the running release is the newest", () => {
    expect(waitingRelease(of(["1.2.0"], ["1.1.0", "operator_approval_required"]))).toBeNull();
    expect(waitingRelease(null)).toBeNull();
  });
  it("is told apart from one that starts in the next maintenance window", () => {
    expect(waitingRelease(of(["1.3.0", "outside_maintenance_window"]))).toEqual({ release: "1.3.0", waitsFor: "window" });
    expect(waitingRelease(of(["1.3.0", "outside_maintenance_window", "operator_approval_required"]))?.waitsFor).toBe("approval");
  });
  it("is never a change of the edition", () => {
    expect(waitingRelease(of(["edition:standard", "outside_maintenance_window"]))).toBeNull();
  });
});
