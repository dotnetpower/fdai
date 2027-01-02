// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, test } from "vitest";
import {
  constraintVerdict,
  describeConstraintReason,
  isTimingReason,
  normalizeConstraintOutcome,
  summarizeConstraintOutcomes,
} from "./constraint-status";

describe("isTimingReason", () => {
  test("a closed maintenance window and an active suppression are timing reasons", () => {
    expect(isTimingReason("maintenance_window_unavailable")).toBe(true);
    expect(isTimingReason("suppression_window_active")).toBe(true);
  });

  test("a release outside the version range or missing data residency is not a timing reason", () => {
    expect(isTimingReason("release_version_outside_range")).toBe(false);
    expect(isTimingReason("data_residency_missing")).toBe(false);
  });
});

describe("constraintVerdict", () => {
    test("a candidate with no blocks passed", () => {
      expect(constraintVerdict({ release_id: "1.6.0", blocks: [] })).toBe("passed");
    });

    test("only timing blocks mean waiting", () => {
      expect(constraintVerdict({
        release_id: "1.6.0",
        blocks: [
          { reason_code: "maintenance_window_unavailable", details: [] },
          { reason_code: "suppression_window_active", details: [] },
        ],
      })).toBe("waiting");
    });

    test("a hard block must not be hidden by a first timing block", () => {
      expect(constraintVerdict({
        release_id: "1.6.0",
        blocks: [
          { reason_code: "maintenance_window_unavailable", details: [] },
          { reason_code: "data_residency_missing", details: ["region unavailable"] },
        ],
      })).toBe("blocked");
    });

    test("an open approval is no block, unless something else keeps the release out", () => {
      const check = (...codes: string[]) => ({ release_id: "1.6.0", blocks: codes.map((reason_code) => ({ reason_code, details: [] })) });
      expect(constraintVerdict(check("operator_approval_required"))).toBe("approval");
      expect(constraintVerdict(check("outside_maintenance_window", "minor_or_major_approval_required"))).toBe("approval");
      expect(constraintVerdict(check("outside_maintenance_window"))).toBe("waiting");
      expect(constraintVerdict(check("operator_approval_required", "release_recalled"))).toBe("blocked");
      expect(describeConstraintReason("operator_approval_required", "ko")).toBe("담당자의 승인을 기다립니다.");
    });

    test("unknown reason codes remain blocked", () => {
      expect(constraintVerdict({
        release_id: "1.6.0",
        blocks: [{ reason_code: "new_constraint", details: [] }],
      })).toBe("blocked");
    });

    test("describes shared constraint reason codes as human-readable sentences", () => {
      expect(describeConstraintReason("maintenance_window_unavailable")).toContain("maintenance window");
      expect(describeConstraintReason("data_residency_mismatch")).toContain("data-residency");
      expect(describeConstraintReason("custom_future_code")).toContain("custom future code");
      expect(describeConstraintReason("maintenance_window_unavailable", "ko")).toContain("유지보수 구간");
      expect(describeConstraintReason("data_residency_mismatch", "ko")).toContain("데이터 상주 정책");
    });

    test("normalizeConstraintOutcome maps unknown or unexpected values to blocking fail-closed", () => {
      expect(normalizeConstraintOutcome("passed")).toBe("passed");
      expect(normalizeConstraintOutcome("waiting")).toBe("waiting");
      expect(normalizeConstraintOutcome("blocking")).toBe("blocking");
      expect(normalizeConstraintOutcome("unexpected_outcome")).toBe("blocking");
      expect(normalizeConstraintOutcome("")).toBe("blocking");
      expect(normalizeConstraintOutcome(null)).toBe("blocking");
      expect(normalizeConstraintOutcome(undefined)).toBe("blocking");
    });

    test("summarizeConstraintOutcomes counts blocking, warning, passed, and total outcomes", () => {
      expect(
        summarizeConstraintOutcomes([
          "passed",
          "waiting",
          "maintenance_window_unavailable",
          "blocking",
          "unexpected_outcome",
          null,
        ]),
      ).toEqual({
        blocking: 3,
        warning: 2,
        passed: 1,
        total: 6,
      });
    });
});
