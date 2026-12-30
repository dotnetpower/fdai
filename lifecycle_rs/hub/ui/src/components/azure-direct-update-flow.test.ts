// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import { HubApiError, type AzureDirectUpdateJob } from "../api";
import {
  abortAvailability,
  buildDirectUpdateCliFallback,
  buildDirectUpdateRequest,
  buildLiveRequestFromDryRun,
  classifyDirectUpdateError,
  isReviewableDryRun,
  liveConfirmationSatisfied,
  riskyLiveOptions,
  sameUpdateRequest,
  type DirectUpdateForm,
} from "./azure-direct-update-panel";
import type { ReviewedDryRun } from "./azure-update-reviewed";

const form: DirectUpdateForm = {
  resourceGroup: " contoso2-fdai-rg-poc ",
  subscriptionId: "sub-1",
  runtime: "auto",
  channel: "RELEASE",
  targetVersion: "",
  components: ["console-v1", "core-control-plane", "operator-service"],
  skipMigrations: false,
  allowRollback: true,
  overrideAgent: false,
};

function job(overrides: Partial<AzureDirectUpdateJob> = {}): AzureDirectUpdateJob {
  return {
    job_id: "azupd-1",
    phase: "ready",
    stage: "verify",
    stage_index: 7,
    stage_total: 7,
    dry_run: true,
    resource_group: "contoso2-fdai-rg-poc",
    subscription_id: "sub-1",
    runtime: "aca",
    channel: "RELEASE",
    requested_version: null,
    resolved_version: "0.5.8",
    components: ["core-control-plane", "operator-service", "console-v1"],
    signature_verified: true,
    already_current: false,
    rollback_triggered: false,
    plan_items: [],
    started_at: "2026-12-24T00:00:00Z",
    message: "ready",
    cli_command: "fdai-hub update-console ...",
    logs: [],
    ...overrides,
  };
}

function reviewedFor(dryRunJob: AzureDirectUpdateJob): ReviewedDryRun {
  return { jobId: dryRunJob.job_id, request: buildDirectUpdateRequest(form, true) };
}

describe("Azure direct update gating", () => {
  it("leaves the report choice alone unless it is switched off, and keeps it for the live run", () => {
    expect(buildDirectUpdateRequest(form, true)).not.toHaveProperty("installation_report");
    const off = buildDirectUpdateRequest({ ...form, noInstallationReport: true }, true);
    expect(off.installation_report).toBe(false);
    expect(sameUpdateRequest(off, buildDirectUpdateRequest(form, true))).toBe(false);
    expect(buildLiveRequestFromDryRun(job(), { jobId: "azupd-1", request: off })?.installation_report).toBe(false);
    expect(buildDirectUpdateCliFallback({
      resourceGroup: "rg", runtime: "aca", releaseHubUrl: "https://hub.msfdai.com", channel: "RELEASE",
      selectedComponents: form.components, noInstallationReport: true, dryRun: true,
    })).toContain("--installation-report off --dry-run");
  });

  it("never offers a live request without a successful, reviewed dry-run", () => {
    const ok = job();
    expect(buildLiveRequestFromDryRun(ok, null)).toBeNull();
    expect(buildLiveRequestFromDryRun(job({ phase: "failed" }), reviewedFor(ok))).toBeNull();
    expect(buildLiveRequestFromDryRun(job({ phase: "running" }), reviewedFor(ok))).toBeNull();
    expect(buildLiveRequestFromDryRun(job({ dry_run: false }), reviewedFor(ok))).toBeNull();
    expect(buildLiveRequestFromDryRun(job({ already_current: true }), reviewedFor(ok))).toBeNull();
    // A dry-run started elsewhere (different job id) is not "reviewed" here.
    expect(buildLiveRequestFromDryRun(job({ job_id: "azupd-other" }), reviewedFor(ok))).toBeNull();
    expect(isReviewableDryRun(ok, reviewedFor(ok))).toBe(true);
  });

  it("builds the live request from the dry-run job's echoed parameters, pinning the resolved version", () => {
    const ok = job();
    const live = buildLiveRequestFromDryRun(ok, reviewedFor(ok));
    expect(live).toEqual({
      resource_group: "contoso2-fdai-rg-poc",
      subscription_id: "sub-1",
      runtime: "aca",
      channel: "RELEASE",
      target_version: "0.5.8",
      components: ["core-control-plane", "operator-service", "console-v1"],
      dry_run: false,
      skip_migrations: false,
      allow_rollback: true,
      override_lifecycle_agent: false,
    });
    expect(riskyLiveOptions(live)).toEqual(["--allow-rollback"]);
  });

  it("takes the subscription of the preview when the page did not name one", () => {
    const ok = job();
    const fromLink = { jobId: ok.job_id, request: buildDirectUpdateRequest({ ...form, subscriptionId: "" }, true) };
    expect(fromLink.request.subscription_id).toBeUndefined();
    expect(buildLiveRequestFromDryRun(ok, fromLink)?.subscription_id).toBe("sub-1");
  });

  it("refuses a live request when the job echo diverges from what was reviewed", () => {
    const ok = job();
    expect(buildLiveRequestFromDryRun(job({ resource_group: "other-rg" }), reviewedFor(ok))).toBeNull();
    expect(buildLiveRequestFromDryRun(job({ channel: "DEV" }), reviewedFor(ok))).toBeNull();
  });

  it("detects form divergence after the dry-run, ignoring only the dry-run flag", () => {
    const reviewed = buildDirectUpdateRequest(form, true);
    expect(sameUpdateRequest(buildDirectUpdateRequest(form, false), reviewed)).toBe(true);
    expect(sameUpdateRequest(buildDirectUpdateRequest({ ...form, skipMigrations: true }, true), reviewed)).toBe(false);
    expect(sameUpdateRequest(buildDirectUpdateRequest({ ...form, targetVersion: "0.5.7" }, true), reviewed)).toBe(false);
    expect(sameUpdateRequest(buildDirectUpdateRequest({ ...form, resourceGroup: "rg-2" }, true), reviewed)).toBe(false);
    // Component order is not a difference.
    expect(
      sameUpdateRequest(
        buildDirectUpdateRequest({ ...form, components: ["operator-service", "console-v1", "core-control-plane"] }, true),
        reviewed,
      ),
    ).toBe(true);
  });

  it("requires typing the exact resource group name to confirm a live run", () => {
    expect(liveConfirmationSatisfied("", "rg-prod")).toBe(false);
    expect(liveConfirmationSatisfied("rg-pro", "rg-prod")).toBe(false);
    expect(liveConfirmationSatisfied("RG-PROD", "rg-prod")).toBe(false);
    expect(liveConfirmationSatisfied(" rg-prod ", "rg-prod")).toBe(true);
    expect(liveConfirmationSatisfied("", "")).toBe(false);
  });

  it("names the current stage for abort and disables abort during DB migration", () => {
    const rollout = abortAvailability(job({ phase: "running", stage: "rollout", stage_index: 6 }));
    expect(rollout).toMatchObject({ allowed: true, stageId: "rollout", stage: { en: "Rollout" } });
    const migrate = abortAvailability(job({ phase: "running", dry_run: false, stage: "migrate", stage_index: 5 }));
    expect(migrate).toMatchObject({ allowed: false, stageId: "migrate" });
    // A check only tries the change and undoes it.
    expect(abortAvailability(job({ phase: "running", stage: "migrate", check_database: true }))).toMatchObject({ allowed: true });
    // Stage id missing: fall back to the stage index.
    expect(abortAvailability(job({ phase: "running", dry_run: false, stage: "", stage_index: 5 })).allowed).toBe(false);
    expect(abortAvailability(job({ phase: "ready" })).allowed).toBe(false);
    expect(abortAvailability(null).allowed).toBe(false);
  });

  it("classifies the catalog trust and live-disabled rejections", () => {
    expect(classifyDirectUpdateError(new HubApiError(409, "catalog_trust_not_configured"))).toBe("catalog-trust");
    expect(classifyDirectUpdateError(new HubApiError(403, "live_execute_not_enabled"))).toBe("live-disabled");
    expect(classifyDirectUpdateError(new HubApiError(500, "boom"))).toBe("other");
    // Any other 403 (also on a dry-run preview) now means the Approver role is required.
    expect(classifyDirectUpdateError(new HubApiError(403, "insufficient_operator_role"))).toBe("approver-required");
    expect(classifyDirectUpdateError(new HubApiError(403, "forbidden"))).toBe("approver-required");
  });
});
