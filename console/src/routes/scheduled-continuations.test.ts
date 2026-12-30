// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { readFileSync } from "node:fs";
import { describe, expect, test } from "vitest";
import { getLocale, setLocale } from "../i18n";
import {
  decodeScheduledContinuations,
  scheduledContinuationColumns,
} from "./scheduled-continuations";

const routeSource = readFileSync(
  new URL("./scheduled-continuations.tsx", import.meta.url),
  "utf8",
);

function payload() {
  return {
    preference: null,
    memories: [],
    policies: [],
    subscriptions: [],
    briefing_runs: [],
    conversations: [],
    conversation_page: {
      has_more: false,
      next_cursor: null,
    },
    scheduled_continuations: [{
      anchor_id: "scheduled-anchor-example",
      task_id: "task-1",
      run_id: "run-1",
      owner_principal_id: "principal-a",
      scope_ref: "scope-a",
      mode: "origin_thread",
      origin: {
        channel_kind: "web",
        channel_ref: "console",
        conversation_ref: "conversation-1",
        thread_ref: null,
        audience: "direct",
      },
      result_digest: "a".repeat(64),
      result_summary: "No critical issues were found.",
      evidence_refs: ["audit:1"],
      observation_started_at: "2026-07-20T08:00:00+00:00",
      observation_ended_at: "2026-07-20T09:00:00+00:00",
      created_at: "2026-07-20T09:00:00+00:00",
      expires_at: "2026-07-27T09:00:00+00:00",
      state: "active",
    }],
  };
}

describe("scheduled continuation cards", () => {
  test("decodes exact run, provenance, scope, origin, and expiry", () => {
    const decoded = decodeScheduledContinuations(payload());
    expect(decoded.continuations[0]?.run_id).toBe("run-1");
    expect(decoded.continuations[0]?.evidence_refs).toEqual(["audit:1"]);
    expect(decoded.continuations[0]?.origin.conversation_ref).toBe("conversation-1");
  });

  test("rejects broadcast and malformed result digests", () => {
    const broadcast = payload();
    broadcast.scheduled_continuations[0]!.origin.audience = "broadcast";
    expect(() => decodeScheduledContinuations(broadcast)).toThrow(/audience/);
    const malformed = payload();
    malformed.scheduled_continuations[0]!.result_digest = "short";
    expect(() => decodeScheduledContinuations(malformed)).toThrow(/SHA-256/);
  });

  test("localizes column headers dynamically when locale changes", () => {
    const previous = getLocale();
    try {
      setLocale("en");
      const enHeader = scheduledContinuationColumns()[0]?.header;
      setLocale("ko");
      const koHeader = scheduledContinuationColumns()[0]?.header;
      expect(enHeader).toBeTruthy();
      expect(koHeader).toBeTruthy();
      expect(koHeader).not.toBe(enHeader);
    } finally {
      setLocale(previous);
    }
  });

  test("binds the Calm Slate master-detail inspector and selected anchor snapshot fact", () => {
    expect(routeSource).toContain('id="scheduled-continuation-detail"');
    expect(routeSource).toContain('rowActionControls="scheduled-continuation-detail"');
    expect(routeSource).toContain('key: "selected_anchor"');
  });
});
