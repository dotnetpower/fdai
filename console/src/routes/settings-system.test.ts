// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import type { AuthContext } from "../auth";
import {
  authenticationMode,
  isCurrentDiagnosticCheck,
  isHealthy,
  normalizeTeamsWorkflowAccountHint,
  personalNotificationPrincipalLabel,
} from "./settings-system";

function auth(overrides: Partial<AuthContext>): AuthContext {
  return {
    devMode: false,
    account: null,
    getAuthorizationHeader: async () => null,
    signIn: async () => undefined,
    signOut: async () => undefined,
    ...overrides,
  };
}

describe("Settings diagnostics health contract", () => {
  it("rejects a probe result superseded by another client or retry", () => {
    expect(isCurrentDiagnosticCheck(4, 3)).toBe(false);
    expect(isCurrentDiagnosticCheck(4, 4)).toBe(true);
  });

  it("accepts only the explicit Operator API health response", () => {
    expect(isHealthy({ status: "ok" })).toBe(true);
    expect(isHealthy({ status: "degraded" })).toBe(false);
    expect(isHealthy({ status: true })).toBe(false);
    expect(isHealthy(null)).toBe(false);
  });
});

describe("Settings authentication mode", () => {
  it("distinguishes local Entra from anonymous development", () => {
    const account = { homeAccountId: "home", localAccountId: "local", username: "user@example.com" };
    expect(authenticationMode(auth({ devMode: true, account }))).toBe("Local Entra");
    expect(authenticationMode(auth({ devMode: true }))).toBe("Development");
  });

  it("distinguishes Azure CLI and production Entra", () => {
    expect(authenticationMode(auth({ devMode: true, localAzureCli: true }))).toBe("Azure CLI");
    expect(authenticationMode(auth({ devMode: false }))).toBe("Microsoft Entra ID");
  });

  it("uses a compact account label for personal notification scope", () => {
    expect(personalNotificationPrincipalLabel(auth({
      account: {
        homeAccountId: "home",
        localAccountId: "local",
        username: "long.user@example.com",
        name: "Long User",
      },
    }))).toBe("Long User");
    expect(personalNotificationPrincipalLabel(auth({
      account: {
        homeAccountId: "home",
        localAccountId: "local",
        username: "long.user@example.com",
      },
    }))).toBe("long.user@example.com");
    expect(personalNotificationPrincipalLabel(auth({ account: null }))).toBeNull();
  });
});

describe("Teams workflow account hint", () => {
  it("normalizes an optional user principal name", () => {
    expect(normalizeTeamsWorkflowAccountHint(undefined)).toBe("");
    expect(
      normalizeTeamsWorkflowAccountHint(" workflow-owner@example.onmicrosoft.com "),
    ).toBe("workflow-owner@example.onmicrosoft.com");
  });

  it("rejects invalid account hints", () => {
    expect(() => normalizeTeamsWorkflowAccountHint("not an account")).toThrow(
      "must be an email-style user principal name",
    );
  });
});
