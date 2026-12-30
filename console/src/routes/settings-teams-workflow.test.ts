// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { readFileSync } from "node:fs";
import { describe, expect, test, vi } from "vitest";
import {
  canSubmitTeamsWorkflow,
  decodeTeamsWorkflowBindingReveal,
  decodeTeamsWorkflowBindingView,
  decodeTeamsWorkflowTestResult,
  maskSavedTeamsWorkflowUrl,
  newTeamsWorkflowTestRequestId,
} from "./settings-teams-workflow.model";

const diagnosticStyles = readFileSync(
  new URL("./settings-webhook-diagnostic.css", import.meta.url),
  "utf8",
);

describe("Teams Workflow binding view", () => {
  test("keeps the URL and action aligned until the form is genuinely narrow", () => {
    expect(diagnosticStyles).toMatch(
      /@container \(max-width: 520px\)[\s\S]*?\.settings-webhook-diagnostic-form\s*\{[\s\S]*?grid-template-columns: minmax\(0, 1fr\)/,
    );
    expect(diagnosticStyles).not.toMatch(
      /@container \(max-width: 620px\)\s*\{(?:(?!@container)[\s\S])*?\.settings-webhook-diagnostic-form\s*\{/,
    );
    expect(diagnosticStyles).toMatch(
      /\.settings-teams-workflow-setup \.settings-webhook-diagnostic-form > \.btn\s*\{[\s\S]*?grid-column: 2;[\s\S]*?grid-row: 1;/,
    );
    expect(diagnosticStyles).toMatch(
      /\.settings-webhook-diagnostic-help\s*\{[\s\S]*?grid-column: 1 \/ -1;[\s\S]*?grid-row: 2;/,
    );
  });

  test("allows an Owner to retest a saved binding without exposing its URL", () => {
    expect(canSubmitTeamsWorkflow("", true)).toBe(true);
    expect(canSubmitTeamsWorkflow("", false)).toBe(false);
    expect(canSubmitTeamsWorkflow("https://example.invalid", false)).toBe(true);
  });

  test("formats a masked Teams Workflows URL from the endpoint identifier", () => {
    expect(
      maskSavedTeamsWorkflowUrl("workflow ...da483a70 / sha256:123456789abc"),
    ).toBe(
      "https://••••••••/workflows/...da483a70/triggers/manual/paths/invoke?sig=••••••••••••",
    );
  });

  test("decodes an audited binding reveal for Contributor, Approver, and Owner roles", () => {
    expect(
      decodeTeamsWorkflowBindingReveal({
        visible: true,
        configured: true,
        binding_version: "version-1",
        endpoint_identifier: "workflow ...da483a70 / sha256:123456789abc",
        webhook_url: "https://example.environment.api.powerplatform.com/workflows/id",
        revealed_at: "2026-09-01T04:00:00Z",
      }),
    ).toEqual({
      bindingVersion: "version-1",
      endpointIdentifier: "workflow ...da483a70 / sha256:123456789abc",
      webhookUrl: "https://example.environment.api.powerplatform.com/workflows/id",
      revealedAt: "2026-09-01T04:00:00Z",
    });
  });

  test("keeps Reader state secret-free", () => {
    expect(decodeTeamsWorkflowBindingView({ visible: false })).toEqual({ visible: false });
  });

  test("decodes secret-free saved-binding metadata", () => {
    expect(decodeTeamsWorkflowBindingView({
      visible: true,
      configured: true,
      binding_version: "version-1",
      endpoint_identifier: "workflow ...da483a70 / sha256:123456789abc",
      observed_at: "2026-09-01T04:00:00Z",
      saved_at: "2026-09-01T03:00:00Z",
    })).toEqual({
      visible: true,
      configured: true,
      bindingVersion: "version-1",
      endpointIdentifier: "workflow ...da483a70 / sha256:123456789abc",
      observedAt: "2026-09-01T04:00:00Z",
      savedAt: "2026-09-01T03:00:00Z",
    });
  });

  test("treats a missing save record as unknown rather than fabricating a time", () => {
    expect(decodeTeamsWorkflowBindingView({
      visible: true,
      configured: true,
      binding_version: "version-1",
      endpoint_identifier: "workflow ...da483a70 / sha256:123456789abc",
      observed_at: "2026-09-01T04:00:00Z",
    })).toEqual({
      visible: true,
      configured: true,
      bindingVersion: "version-1",
      endpointIdentifier: "workflow ...da483a70 / sha256:123456789abc",
      observedAt: "2026-09-01T04:00:00Z",
      savedAt: null,
    });
  });

  test("refuses a response that returns the saved endpoint value", () => {
    expect(() => decodeTeamsWorkflowBindingView({
      visible: true,
      configured: true,
      binding_version: "version-1",
      endpoint_identifier: "workflow ...da483a70 / sha256:123456789abc",
      observed_at: "2026-09-01T04:00:00Z",
      webhook_url: "https://example.environment.api.powerplatform.com/signed",
    })).toThrow("MUST NOT return the saved endpoint value");

    expect(() => decodeTeamsWorkflowBindingView({
      visible: true,
      configured: true,
      binding_version: "version-1",
      endpoint_identifier: "workflow ...da483a70 / sha256:123456789abc",
      observed_at: "2026-09-01T04:00:00Z",
      channels: [
        {
          channel_id: "ch-1",
          label: "Ch 1",
          binding_version: "v1",
          endpoint_identifier: "workflow ...da483a70 / sha256:123456789abc",
          enabled: true,
          webhook_url: "https://example.environment.api.powerplatform.com/signed",
        },
      ],
    })).toThrow("MUST NOT return the saved endpoint value");

    expect(() => decodeTeamsWorkflowBindingView({
      visible: true,
      configured: true,
      binding_version: "version-1",
      endpoint_identifier: "workflow ...da483a70 / sha256:123456789abc",
      observed_at: "2026-09-01T04:00:00Z",
      delivery_targets: ["invalid-target"],
    })).toThrow("invalid target");
  });

  test("reports an unconfigured binding without metadata", () => {
    expect(decodeTeamsWorkflowBindingView({ visible: true, configured: false })).toEqual({
      visible: true,
      configured: false,
    });
  });

  test.each([
    { visible: true, configured: true, binding_version: "", observed_at: "2026-09-01T04:00:00Z" },
    { visible: true, configured: true, binding_version: "v", endpoint_identifier: "id", observed_at: "not-a-time" },
    { visible: true, configured: true, binding_version: "v", endpoint_identifier: "id" },
  ])("rejects malformed binding metadata %#", (value) => {
    expect(() => decodeTeamsWorkflowBindingView(value)).toThrow();
  });
});

describe("Teams Workflow diagnostic model", () => {
  test("decodes only a secret-free accepted result", () => {
    expect(decodeTeamsWorkflowTestResult({
      request_id: "teams-workflow-test-1",
      saved: true,
      binding_version: "version-1",
      saved_at: "2026-08-27T11:59:59+00:00",
      accepted: true,
      provider_status: 202,
      workflow_run_id: "run-1",
      tested_at: "2026-08-27T12:00:00+00:00",
    })).toEqual({
      requestId: "teams-workflow-test-1",
      saved: true,
      bindingVersion: "version-1",
      savedAt: "2026-08-27T11:59:59+00:00",
      accepted: true,
      providerStatus: 202,
      workflowRunId: "run-1",
      testedAt: "2026-08-27T12:00:00+00:00",
    });
  });

  test("preserves a confirmed save when the provider test is rejected", () => {
    expect(decodeTeamsWorkflowTestResult({
      request_id: "teams-workflow-test-1",
      saved: true,
      binding_version: "version-1",
      saved_at: "2026-08-27T11:59:59+00:00",
      accepted: false,
      provider_status: 400,
      workflow_run_id: null,
      tested_at: "2026-08-27T12:00:00+00:00",
    })).toMatchObject({
      saved: true,
      accepted: false,
      providerStatus: 400,
    });
  });

  test.each([
    null,
    { accepted: false, provider_status: 202, request_id: "r", tested_at: "2026-08-27T12:00:00Z" },
    { saved: true, accepted: true, provider_status: 500, request_id: "r", tested_at: "2026-08-27T12:00:00Z" },
    { saved: true, accepted: true, provider_status: 202, request_id: "r", tested_at: "not-a-time" },
  ])("rejects malformed result %#", (value) => {
    expect(() => decodeTeamsWorkflowTestResult(value)).toThrow();
  });

  test("explains a stale Operator API response", () => {
    expect(() => decodeTeamsWorkflowTestResult({
      accepted: true,
      provider_status: 202,
      request_id: "r",
      tested_at: "2026-08-27T12:00:00Z",
    })).toThrow("Restart or upgrade the Operator API");
  });

  test("generates a fresh namespaced request id", () => {
    vi.spyOn(globalThis.crypto, "randomUUID").mockReturnValue(
      "00000000-0000-0000-0000-000000000000",
    );
    expect(newTeamsWorkflowTestRequestId()).toBe(
      "teams-workflow-test-00000000-0000-0000-0000-000000000000",
    );
  });

  test("decodes per-channel test outcome metadata", () => {
    const view = decodeTeamsWorkflowBindingView({
      visible: true,
      configured: true,
      binding_version: "v-1",
      endpoint_identifier: "workflow ...20d157b4 / sha256:ca8f66c6e564",
      observed_at: "2026-08-27T12:00:00Z",
      saved_at: "2026-08-27T11:55:00Z",
      channels: [
        {
          channel_id: "ch-ca8f66c6e564",
          label: "Ops Primary",
          binding_version: "v-1",
          endpoint_identifier: "workflow ...20d157b4 / sha256:ca8f66c6e564",
          enabled: true,
          saved_at: "2026-08-27T11:55:00Z",
          last_tested_at: "2026-08-27T12:00:00Z",
          last_test_status: 202,
          last_test_accepted: true,
        },
      ],
    });
    expect(view.visible && view.configured && view.channels?.[0]).toEqual({
      channelId: "ch-ca8f66c6e564",
      label: "Ops Primary",
      bindingVersion: "v-1",
      endpointIdentifier: "workflow ...20d157b4 / sha256:ca8f66c6e564",
      enabled: true,
      savedAt: "2026-08-27T11:55:00Z",
      lastTestedAt: "2026-08-27T12:00:00Z",
      lastTestStatus: 202,
      lastTestAccepted: true,
    });
  });
});
