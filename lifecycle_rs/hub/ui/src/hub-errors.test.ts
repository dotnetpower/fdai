// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import { HubApiError } from "./api";
import { describeApproverActionError, describeHubError, isApproverRequired, isAuthFailure } from "./hub-errors";

describe("Hub reason code messages", () => {
  it("maps known reason codes to EN and KO messages instead of the raw error text", () => {
    const err = new HubApiError(409, "catalog_trust_not_configured");
    expect(describeHubError(err, "en")).toContain("Catalog trust is not configured");
    expect(describeHubError(err, "ko")).toContain("카탈로그 신뢰");
    expect(describeHubError(err, "ko")).not.toContain("Hub API 409");
  });

  it("falls back to localized status text for unknown codes and auth failures", () => {
    expect(describeHubError(new HubApiError(500, "weird_code"), "ko")).toBe(
      "Hub가 요청을 거부했습니다 (HTTP 500, weird_code).",
    );
    expect(describeHubError(new HubApiError(401, "token_expired"), "en")).toContain("Sign in again");
    expect(isAuthFailure(new HubApiError(403, "x"))).toBe(true);
    expect(isAuthFailure(new HubApiError(404, "x"))).toBe(false);
    expect(describeHubError(new DOMException("t", "TimeoutError"), "en")).toBe("The Hub did not answer in time.");
  });
});

describe("Approver-gated action errors", () => {
  it("maps a role 403 to a localized Approver message but keeps signature 403 reasons", () => {
    const role = new HubApiError(403, "insufficient_operator_role");
    expect(isApproverRequired(role)).toBe(true);
    expect(describeApproverActionError(role, "en")).toContain("requires the Approver role");
    expect(describeApproverActionError(new HubApiError(403, "forbidden"), "ko")).toContain("Approver 역할");
    const sig = new HubApiError(403, "old_key_signature_required");
    expect(isApproverRequired(sig)).toBe(false);
    expect(describeApproverActionError(sig, "en")).toContain("current installation key");
    expect(describeHubError(new HubApiError(422, "break_glass_window_too_long"), "ko")).toContain("24시간");
  });
});
