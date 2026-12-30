// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, test } from "vitest";
import { parseRuntimeNumericInput } from "./settings-runtime";
import { decodeRuntimeSettings, initialRuntimeDraft } from "./settings-runtime.model";

const payload = {
  revision: 2,
  can_manage: true,
  updated_at: "2026-07-24T00:00:00Z",
  updated_by: "owner-1",
  integrations: [
    {
      key: "teams-a1-approval-send",
      source: "core-control-plane",
      observed: true,
      configured: true,
      ready: true,
      mode: "enabled",
      reason: null,
    },
    {
      key: "teams-a1-approval-callback",
      source: "operator-service",
      observed: false,
      configured: false,
      ready: false,
      mode: "disabled",
      reason: "prerequisites are owned by another runtime and were not observed",
    },
  ],
  runtime: {
    environment: "prod",
    state_store_durable: true,
    autonomy_default: "shadow",
    pantheon_enabled: true,
    workflow_observation_enabled: true,
    primary_transport_configured: true,
    auxiliary_transport_configured: true,
    case_history_configured: false,
  },
  teams_a1_onboarding: {
    revision: 1,
    state: "plan-requested",
    environment: "prod",
    can_manage: true,
    execution_authority: false,
  },
  settings: [
    {
      key: "irp.enabled",
      group: "investigation",
      value_type: "boolean",
      environment_value: false,
      override_value: true,
      effective_value: true,
      minimum: null,
      maximum: null,
      options: [],
      restart_required: false,
      available: true,
      unavailable_reason: null,
    },
    {
      key: "analyzer.budget_seconds",
      group: "analysis",
      value_type: "number",
      environment_value: 60,
      override_value: null,
      effective_value: 60,
      minimum: 1,
      maximum: 3600,
      options: [],
      restart_required: false,
      available: true,
      unavailable_reason: null,
    },
    {
      key: "conversation.answer_continuity.enabled",
      group: "conversation",
      value_type: "boolean",
      environment_value: false,
      override_value: true,
      effective_value: true,
      minimum: null,
      maximum: null,
      options: [],
      restart_required: true,
      available: true,
      unavailable_reason: null,
    },
    {
      key: "conversation.t2_escalation.aggressive_enabled",
      group: "conversation",
      value_type: "boolean",
      environment_value: true,
      override_value: null,
      effective_value: true,
      minimum: null,
      maximum: null,
      options: [],
      restart_required: false,
      available: true,
      unavailable_reason: null,
    },
    {
      key: "conversation.prompt_ablation.profile",
      group: "conversation",
      value_type: "enum",
      environment_value: "NONE",
      override_value: "TOOLS",
      effective_value: "TOOLS",
      minimum: null,
      maximum: null,
      options: ["NONE", "PACKS", "TOOLS", "OPERATOR-MEMORY", "SKILLS", "OPTIONAL-CONTEXT"],
      restart_required: true,
      available: true,
      unavailable_reason: null,
    },
    {
      key: "logging.app_insights.llm_tracing.enabled",
      group: "diagnostics",
      value_type: "boolean",
      environment_value: false,
      override_value: true,
      effective_value: true,
      minimum: null,
      maximum: null,
      options: [],
      restart_required: false,
      available: true,
      unavailable_reason: null,
    },
    {
      key: "logging.app_insights.llm_prompt_capture.enabled",
      group: "diagnostics",
      value_type: "boolean",
      environment_value: false,
      override_value: true,
      effective_value: true,
      minimum: null,
      maximum: null,
      options: [],
      restart_required: false,
      available: true,
      unavailable_reason: null,
    },
  ],
};

describe("runtime settings model", () => {
  test("decodes source, effective values, and initial draft", () => {
    const view = decodeRuntimeSettings(payload);

    expect(view.revision).toBe(2);
    expect(view.settings[0]?.overrideValue).toBe(true);
    expect(view.integrations[0]?.ready).toBe(true);
    expect(view.integrations[0]?.source).toBe("core-control-plane");
    // An unobserved row is distinct from an unconfigured one so an operator
    // acts on the runtime that actually owns the prerequisites.
    expect(view.integrations[1]?.observed).toBe(false);
    expect(view.integrations[1]?.source).toBe("operator-service");
    expect(view.runtime.autonomyDefault).toBe("shadow");
    expect(view.teamsA1Onboarding).toEqual({
      revision: 1,
      state: "plan-requested",
      environment: "prod",
      canManage: true,
      executionAuthority: false,
    });
    expect(initialRuntimeDraft(view)).toEqual({
      "irp.enabled": true,
      "analyzer.budget_seconds": 60,
      "conversation.answer_continuity.enabled": true,
      "conversation.t2_escalation.aggressive_enabled": true,
      "conversation.prompt_ablation.profile": "TOOLS",
      "logging.app_insights.llm_tracing.enabled": true,
      "logging.app_insights.llm_prompt_capture.enabled": true,
    });
  });

  test("defaults source and observed for a legacy integration row", () => {
    const view = decodeRuntimeSettings({
      ...payload,
      integrations: [
        { key: "gitops", configured: true, ready: true, mode: "enabled", reason: null },
      ],
    });

    expect(view.integrations[0]?.source).toBe("unspecified");
    expect(view.integrations[0]?.observed).toBe(true);
  });

  test("defaults missing legacy Teams onboarding state without granting authority", () => {
    const { teams_a1_onboarding: _ignored, ...legacy } = payload;
    const view = decodeRuntimeSettings(legacy);

    expect(view.teamsA1Onboarding).toEqual({
      revision: 0,
      state: "not-configured",
      environment: "prod",
      canManage: false,
      executionAuthority: false,
    });
  });

  test("rejects an unknown integration source", () => {
    expect(() => decodeRuntimeSettings({
      ...payload,
      integrations: [{ ...payload.integrations[0], source: "somewhere-else" }],
    })).toThrow(/source is invalid/);
  });

  test("rejects duplicate keys", () => {
    expect(() => decodeRuntimeSettings({
      ...payload,
      settings: [payload.settings[0], payload.settings[0]],
    })).toThrow(/unique/);
  });

  test("rejects out-of-range and non-integer values", () => {
    expect(() => decodeRuntimeSettings({
      ...payload,
      settings: [{
        ...payload.settings[1],
        effective_value: 5000,
      }],
    })).toThrow(/above maximum/);
    expect(() => decodeRuntimeSettings({
      ...payload,
      settings: [{
        ...payload.settings[1],
        value_type: "integer",
        effective_value: 1.5,
      }],
    })).toThrow(/integer/);
  });

  test("rejects unsafe runtime and integration status values", () => {
    expect(() => decodeRuntimeSettings({
      ...payload,
      integrations: [{ ...payload.integrations[0], mode: "execute" }],
    })).toThrow(/mode is invalid/);
    expect(() => decodeRuntimeSettings({
      ...payload,
      runtime: { ...payload.runtime, environment: "customer-a" },
    })).toThrow(/environment is invalid/);
  });

  test("rejects blank, NaN, non-integer, and out-of-range numeric input edits", () => {
    const intSetting = { valueType: "integer" as const, minimum: 10, maximum: 300 };
    const floatSetting = { valueType: "number" as const, minimum: 0.1, maximum: 1.0 };

    expect(parseRuntimeNumericInput("", intSetting)).toBeNull();
    expect(parseRuntimeNumericInput("   ", intSetting)).toBeNull();
    expect(parseRuntimeNumericInput("abc", intSetting)).toBeNull();
    expect(parseRuntimeNumericInput("12.5", intSetting)).toBeNull();
    expect(parseRuntimeNumericInput("5", intSetting)).toBeNull();
    expect(parseRuntimeNumericInput("301", intSetting)).toBeNull();
    expect(parseRuntimeNumericInput("60", intSetting)).toBe(60);

    expect(parseRuntimeNumericInput("0.5", floatSetting)).toBe(0.5);
    expect(parseRuntimeNumericInput("0.05", floatSetting)).toBeNull();
    expect(parseRuntimeNumericInput("1.5", floatSetting)).toBeNull();
  });
});
