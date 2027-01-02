// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import type { Evaluation } from "./api";
import { releaseAwaitingApproval } from "./update-policy";

const of = (...checks: [string, ...string[]][]): Evaluation => ({
  outcome: "waiting", target_release_id: null, plan_id: null, evaluated_at: "2026-10-01T00:00:00Z",
  checks: checks.map(([release_id, ...codes]) => ({
    release_id, blocks: codes.map((reason_code) => ({ reason_code, details: [] })),
  })),
});

describe("the release that waits for an approval", () => {
  it("is the newest one that nothing else keeps out", () => {
    const approval = "operator_approval_required";
    expect(releaseAwaitingApproval(of(["1.3.0", "release_recalled", approval], ["1.2.0", approval], ["1.1.0", approval]))).toBe("1.2.0");
  });
  it("is none when the running release is the newest", () => {
    expect(releaseAwaitingApproval(of(["1.2.0"], ["1.1.0", "operator_approval_required"]))).toBeNull();
    expect(releaseAwaitingApproval(null)).toBeNull();
  });
});
