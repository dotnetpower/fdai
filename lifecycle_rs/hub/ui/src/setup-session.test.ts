// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import type { BootstrapExecution, BootstrapStatus } from "./api";
import { describeAzureSignIn } from "./components/onboarding-launchpad";
import { azureReleaseStanding } from "./release-order";
import { describeSetupSession } from "./setup-session";

const now = new Date("2026-12-28T10:00:00Z");
const stages = ["providers_rg", "acr_images", "db_migrations"].map((id) => ({ id, status: "pending" }));
const run = (over: Partial<BootstrapExecution> = {}): BootstrapExecution => ({
  status: "running", dry_run: false, resource_group: "contoso-rg", started_at: "2026-12-28T09:49:30Z",
  current_stage: "acr_images", stage_timings: stages, ...over,
});
const status = (phase: string, over: Partial<BootstrapStatus> = {}): BootstrapStatus => ({
  phase, deployment_ready: false, console_url: null, message: "",
  guided_profile: {} as BootstrapStatus["guided_profile"], ...over,
});

describe("describeSetupSession", () => {
  it("stays quiet without an open wizard session", () => {
    expect(describeSetupSession(null, "en", now)).toBeNull();
    expect(describeSetupSession(status("idle"), "en", now)).toBeNull();
    expect(describeSetupSession(status("ready", { request_id: "r", execution: run({ status: "succeeded" }) }), "en", now)).toBeNull();
    // A failed sign-in is not a stopped installation.
    expect(describeSetupSession(status("failed"), "en", now)).toBeNull();
  });

  it("names the running installation, its stage, and the time since the start", () => {
    const session = describeSetupSession(status("working", { execution: run() }), "ko", now);
    expect(session).toEqual({
      kind: "running", title: "contoso-rg 설치 중",
      detail: "3단계 중 2단계 · ACR 및 컨테이너 이미지 준비 · 10분 지남", action: "진행 보기",
    });
  });

  it("does not call a dry run or a network test an installation", () => {
    for (const execution of [run({ dry_run: true }), null]) {
      expect(describeSetupSession(status("working", { execution }), "en", now)?.title).toBe("The setup wizard is working");
    }
  });

  it("offers to continue a stopped installation at the stage that stopped", () => {
    for (const phase of ["failed", "interrupted", "blocked"]) {
      const session = describeSetupSession(status(phase, {
        request_id: "r", execution: run({ status: "failed", current_stage: null, failed_stage: "db_migrations" }),
      }), "en", now);
      expect(session?.kind).toBe("stopped");
      expect(session?.detail).toBe("Stage 3 of 3 · Database migration · Finished stages are kept.");
      expect(session?.action).toBe("Continue");
    }
  });

  it("points at a plan that waits for approval, also after a dry run", () => {
    expect(describeSetupSession(status("review", { request_id: "r" }), "en", now)?.kind).toBe("waiting");
    const dry = run({ dry_run: true, status: "succeeded" });
    expect(describeSetupSession(status("unverified", { execution: dry }), "en", now)?.kind).toBe("waiting");
    expect(describeSetupSession(status("unverified", { execution: run({ status: "succeeded" }) }), "en", now)).toBeNull();
  });
});

describe("azureReleaseStanding", () => {
  it("says latest only when there is a version to compare with", () => {
    expect(azureReleaseStanding("0.6.99", "0.6.104")).toBe("update");
    expect(azureReleaseStanding("0.6.104", "0.6.104")).toBe("latest");
    expect(azureReleaseStanding("0.6.99", "")).toBe("unverified");
    expect(azureReleaseStanding(null, "0.6.104")).toBe("unknown");
  });
});

describe("describeAzureSignIn", () => {
  const ops = { principal: "ops@example.com", is_default: true };

  it("names the account that the wizard will use", () => {
    expect(describeAzureSignIn(status("idle", { detected_accounts: [ops] }), "en")).toBe("ops@example.com");
    expect(describeAzureSignIn(status("idle", { accounts: [{ user: "me@example.com" }], detected_accounts: [ops] }), "en")).toBe("me@example.com");
    expect(describeAzureSignIn(status("idle", { accounts: [{ user: "userAssignedIdentity", is_managed_identity: true }] }), "ko")).toBe("VM 관리 ID");
  });

  it("does not pick one of several accounts, and says nothing without a sign-in", () => {
    expect(describeAzureSignIn(status("idle", { detected_accounts: [ops, { principal: "b@example.com" }] }), "ko")).toBe("계정 2개, 마법사에서 선택");
    expect(describeAzureSignIn(status("idle", { detected_accounts: [] }), "en")).toBe("");
    expect(describeAzureSignIn(null, "en")).toBe("");
  });
});
