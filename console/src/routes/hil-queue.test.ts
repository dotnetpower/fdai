// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { readFileSync } from "node:fs";
import { describe, expect, test } from "vitest";
import { OperatorApiError } from "../api";
import type { HilQueueItem } from "../types";
import {
  actionKindTitle,
  approvalCanApprove,
  approvalCanReject,
  approvalCanDecide,
  approvalExpiryBadge,
  approvalSearchText,
  blastScopeLabel,
  loadHilQueueState,
  nextApprovalExpiryDelay,
  rollbackKindLabel,
} from "./hil-queue";

function item(expiresAt: string | null): HilQueueItem {
  return { ttl_expires_at: expiresAt } as HilQueueItem;
}

describe("approval queue source state", () => {
  test("renders optional projection absence as unavailable", async () => {
    const client = {
      listHilQueue: async () => {
        throw new OperatorApiError(503, "unavailable", "projection-unavailable");
      },
    };

    await expect(loadHilQueueState(client, "")).resolves.toEqual({
      status: "unavailable",
      message: expect.any(String),
    });
  });

  test("preserves unexpected failures as errors", async () => {
    const client = {
      listHilQueue: async () => { throw new OperatorApiError(500, "broken"); },
    };

    await expect(loadHilQueueState(client, "restart")).resolves.toEqual({
      status: "error",
      message: "broken",
    });
  });
});

describe("approval expiry clock", () => {
  test("schedules the nearest future expiry and ignores expired or missing TTLs", () => {
    const now = Date.parse("2026-07-17T09:00:00Z");
    expect(nextApprovalExpiryDelay([
      item(null),
      item("2026-07-17T08:59:00Z"),
      item("2026-07-17T09:00:05Z"),
      item("2026-07-17T09:00:20Z"),
    ], now)).toBe(5_020);
    expect(nextApprovalExpiryDelay([item(null), item("2026-07-17T08:59:00Z")], now))
      .toBeNull();
  });

  test("ignores malformed future timestamps", () => {
    const now = Date.parse("2026-07-17T09:00:00Z");
    expect(nextApprovalExpiryDelay([item("not-a-time")], now)).toBeNull();
  });
});

describe("approval search evidence", () => {
  test("indexes action, resource, event, correlation, reason, and rules case-insensitively", () => {
    const approval = {
      idempotency_key: "idem-1",
      action_kind: "Compute.Restart",
      target_resource_ref: "Resource-A",
      event_id: "EVENT-1",
      correlation_id: "CORR-1",
      incident_available: false,
      reason: "Risk Gate",
      reasons: ["Verifier Review"],
      citing_rule_ids: ["Rule.Example"],
      requested_at: "2026-07-17T09:00:00Z",
      approval_id: "approval-1",
      action_id: "action-1",
      mode: "shadow",
      stop_condition: "health probe fails",
      rollback_kind: "pr_revert",
      rollback_reference: null,
      blast_radius_scope: "single_resource",
      blast_radius_count: 1,
      blast_radius_rate_per_minute: null,
      blast_radius_summary: "1 resource",
      ttl_expires_at: null,
      decision_requestable: false,
      decision_unavailable_reason: "missing_expiry",
      development_owner_only: false,
      development_self_approval_available: false,
      development_binding: null,
    } satisfies HilQueueItem;
    const text = approvalSearchText(approval);
    for (const expected of ["compute.restart", "resource-a", "event-1", "corr-1", "risk gate", "verifier review", "rule.example"]) {
      expect(text).toContain(expected);
    }
  });
});

describe("approval decision availability", () => {
  const requestable = {
    approval_id: "approval-1",
    ttl_expires_at: "2026-07-17T09:10:00Z",
    decision_requestable: true,
    decision_unavailable_reason: null,
  } as HilQueueItem;
  const now = Date.parse("2026-07-17T09:00:00Z");

  test("offers approval of an Owner-only development park only to its Owner", () => {
    expect(approvalCanApprove(requestable)).toBe(true);
    expect(approvalCanApprove({ ...requestable, development_owner_only: true })).toBe(false);
    expect(approvalCanApprove({
      ...requestable,
      development_owner_only: true,
      development_self_approval_available: true,
    })).toBe(true);
    const source = readFileSync(new URL("./hil-queue.tsx", import.meta.url), "utf8");
    expect(source).toContain("approvals.developmentOwnerOnly");
  });

  test("lets the requesting Owner reject only an Owner-only development park", () => {
    const ownPark = { ...requestable, development_self_approval_available: true };
    expect(approvalCanReject(requestable)).toBe(true);
    expect(approvalCanReject({ ...requestable, development_owner_only: true })).toBe(true);
    expect(approvalCanReject(ownPark)).toBe(false);
    expect(approvalCanReject({ ...ownPark, development_owner_only: true })).toBe(true);
    const source = readFileSync(new URL("./hil-queue.tsx", import.meta.url), "utf8");
    expect(source).toContain("approvalCanReject(item)");
  });

  test("requires authoritative live requestability and a future expiry", () => {
    expect(approvalCanDecide(requestable, now, "live")).toBe(true);
    expect(approvalCanDecide(requestable, now, "sample")).toBe(false);
    expect(approvalCanDecide(
      { ...requestable, decision_requestable: false, decision_unavailable_reason: "missing_action_hash" },
      now,
      "live",
    )).toBe(false);
    expect(approvalCanDecide(
      { ...requestable, ttl_expires_at: "2026-07-17T08:59:00Z" },
      now,
      "live",
    )).toBe(false);
  });

  describe("report-line contact consent", () => {
    test("keeps contact consent separate from action approval controls", () => {
      const source = readFileSync(new URL("./hil-queue.tsx", import.meta.url), "utf8");
      const catalog = readFileSync(
        new URL("./i18n/approvals.en.json", import.meta.url),
        "utf8",
      );

      expect(source).toContain("client.reportLineContactRequests()");
      expect(source).toContain("client.decideReportLineContact(");
      expect(source).toContain("approvals.sendContact");
      expect(source).toContain("approvals.declineContact");
      expect(source).toContain("approvals.contactTechnicalDetails");
      expect(source).toContain("<details>");
      expect(catalog).toContain("Sending the request does not approve");
    });

    test("keeps synthetic approval references out of unsupported live detail routes", () => {
      const source = readFileSync(new URL("./hil-queue.tsx", import.meta.url), "utf8");

      expect(source).not.toContain('routeHref("workflow-builder"');
      expect(source).toContain('dataMode === "live"');
      expect(source).toContain('architectureHref(item.target_resource_ref)');
      expect(source).toContain('routeHref("rules"');
      expect(source).toContain("item.incident_available");
    });

    test("formats localized action titles, rollback contracts, blast scopes, and TTL countdown badges", () => {
      const now = Date.parse("2026-07-17T09:00:00Z");
      expect(actionKindTitle("ops.start-vm")).toBe("Start virtual machine");
      expect(actionKindTitle("custom.unknown")).toBe("custom.unknown");
      expect(rollbackKindLabel("pr_revert")).toBe("PR revert");
      expect(blastScopeLabel("single_resource")).toBe("Single resource");
      expect(approvalExpiryBadge("2026-07-17T09:10:00Z", now)).toEqual({
        kind: "warning",
        label: "Expires in 10m",
      });
      expect(approvalExpiryBadge("2026-07-17T08:50:00Z", now)).toEqual({
        kind: "danger",
        label: "Expired 10m ago",
      });
    });
  });
});
