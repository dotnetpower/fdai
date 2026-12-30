// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import type { RcaView } from "../types";
import {
  buildRcaPendingViewSnapshot,
  MAX_RCA_CORRELATION_ID_LENGTH,
  normalizeRcaCorrelationId,
  rcaCorrelationHref,
} from "./rca";
import { hasRecordedRca, linkedRcaResponse } from "./rca.presentation";

function view(hypotheses: RcaView["hypotheses"]): RcaView {
  return {
    correlation_id: "correlation-1",
    incident_id: "incident-1",
    hypotheses,
    response: null,
  };
}

describe("RCA availability", () => {
  it("does not treat a generic response fallback as recorded RCA", () => {
    expect(hasRecordedRca({
      ...view([]),
      response: {
        hypothesis_seq: 1,
        source_seq: 2,
        verdict: "unknown",
        decision: null,
        action_kind: "incident.members",
        action_type_id: null,
        mode: "shadow",
        rollback_reference: null,
        recorded_at: "2026-07-28T07:11:38Z",
      },
    })).toBe(false);
  });

  it("requires at least one evidence-backed hypothesis", () => {
    expect(hasRecordedRca(view([{
      seq: 1,
      tier: "t0",
      outcome: "grounded",
      grounded: true,
      cause_domain: "infrastructure",
      cause: "Configuration changed before the failure.",
      confidence: 1,
      reason: null,
      citations: [],
      remediation_ref: null,
      causal_chain: null,
      mode: "shadow",
      recorded_at: "2026-07-28T07:11:38Z",
    }]))).toBe(true);
  });

  it("normalizes and bounds RCA correlation IDs", () => {
    expect(normalizeRcaCorrelationId("  corr-123  ")).toBe("corr-123");
    expect(normalizeRcaCorrelationId("x".repeat(MAX_RCA_CORRELATION_ID_LENGTH + 1))).toBe("");
    expect(normalizeRcaCorrelationId("bad\nid")).toBe("");
    expect(rcaCorrelationHref("  corr-123  ")).toBe("/root-cause-analysis?correlation=corr-123");
    expect(rcaCorrelationHref("   ")).toBe("/root-cause-analysis");
  });
});

describe("RCA response association", () => {
  const grounded = view([{
    seq: 1,
    tier: "t1",
    outcome: "grounded",
    grounded: true,
    cause_domain: "infrastructure",
    cause: "Configuration changed before the failure.",
    confidence: 0.9,
    reason: null,
    citations: [{ kind: "change", ref: "change-1" }],
    remediation_ref: "rollback-1",
    causal_chain: null,
    mode: "shadow",
    recorded_at: "2026-07-28T07:11:38Z",
  }]);
  const response: NonNullable<RcaView["response"]> = {
    hypothesis_seq: 1,
    source_seq: 2,
    verdict: "auto",
    decision: "approved",
    action_kind: "risk_gate.unified",
    action_type_id: "config.rollback",
    mode: "shadow",
    rollback_reference: "rollback-1",
    recorded_at: "2026-07-28T07:12:38Z",
  };

  it("keeps an action response for a grounded primary hypothesis", () => {
    expect(linkedRcaResponse({ ...grounded, response })).toEqual(response);
  });

  it("suppresses a response when the primary hypothesis abstained", () => {
    expect(linkedRcaResponse({
      ...grounded,
      hypotheses: [{ ...grounded.hypotheses[0]!, outcome: "abstained", grounded: false }],
      response,
    })).toBeNull();
  });

  it("suppresses the generic incident-members audit fallback", () => {
    expect(linkedRcaResponse({
      ...grounded,
      response: {
        ...response,
        verdict: "unknown",
        action_kind: "incident.members",
        action_type_id: null,
      },
    })).toBeNull();
  });

  it("suppresses a response associated with an older hypothesis", () => {
    expect(linkedRcaResponse({
      ...grounded,
      response: { ...response, hypothesis_seq: 2, source_seq: 3 },
    })).toBeNull();
  });
});

describe("RCA pending screen context", () => {
  it("publishes no stale hypothesis or response while a same-route reload is pending", () => {
    expect(buildRcaPendingViewSnapshot("correlation-1", "loading")).toMatchObject({
      routeId: "rca",
      headline: "Loading recorded RCA",
      facts: [
        { key: "correlation_id", value: "correlation-1" },
        { key: "load_status", value: "loading" },
      ],
      records: { hypotheses: [], response: [] },
    });
  });

  it("keeps an error context free of the previous ready result", () => {
    expect(buildRcaPendingViewSnapshot("correlation-1", "error")).toMatchObject({
      headline: "RCA could not be loaded",
      records: { hypotheses: [], response: [] },
    });
  });
});
