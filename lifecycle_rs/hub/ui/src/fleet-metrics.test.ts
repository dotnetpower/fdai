// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, test } from "vitest";
import type { InstallationSummary } from "./api";
import {
  buildAgentConnectCommand,
  buildAzureDeployCommand,
  computeFleetCounts,
  computeVersionDistribution,
  resolveLifecycleStage,
  resolveOperatorStatus,
  resolveReportFreshness,
} from "./fleet-metrics";

function sampleInstallation(overrides: Partial<InstallationSummary> = {}): InstallationSummary {
  return {
    installation_id: "inst-demo",
    channel: "DEV",
    version_range: "*",
    current_release: null,
    target_release_id: "0.5.1",
    outcome: "issued",
    health: "unknown",
    next_window_starts_at: null,
    next_window_ends_at: null,
    next_window_open: false,
    last_evaluated_at: "2026-12-14T05:41:04Z",
    ...overrides,
  };
}

describe("fleet-metrics", () => {
  test("classifies unreported vs recent vs stale freshness truthfully", () => {
    const now = new Date("2026-12-14T12:00:00Z");
    expect(resolveReportFreshness(sampleInstallation(), now)).toBe("never_reported");
    expect(
      resolveReportFreshness(
        sampleInstallation({ current_release: "0.5.1", reported_at: "2026-12-14T11:30:00Z" }),
        now,
      ),
    ).toBe("recent");
    expect(
      resolveReportFreshness(
        sampleInstallation({ current_release: "0.5.0", reported_at: "2026-12-10T00:00:00Z" }),
        now,
      ),
    ).toBe("stale");
  });

  test("derives lifecycle stages distinguishing plan issuance from reported install", () => {
    expect(resolveLifecycleStage(sampleInstallation())).toBe("plan_issued_awaiting_agent");
    expect(resolveLifecycleStage(sampleInstallation({ outcome: null, target_release_id: null }))).toBe(
      "enrolled_awaiting_report",
    );
    expect(
      resolveLifecycleStage(
        sampleInstallation({ current_release: "0.5.0", target_release_id: "0.5.1", outcome: "issued" }),
      ),
    ).toBe("upgrade_plan_issued");
    expect(
      resolveLifecycleStage(
        sampleInstallation({
          current_release: "0.5.1",
          target_release_id: "0.5.1",
          outcome: "up-to-date",
          health: "healthy",
        }),
      ),
    ).toBe("up_to_date");
  });

  test("computes version distribution placing reported versions ahead of unreported", () => {
    const buckets = computeVersionDistribution(
      [
        sampleInstallation({ installation_id: "a", current_release: null }),
        sampleInstallation({ installation_id: "b", current_release: "0.5.1" }),
        sampleInstallation({ installation_id: "c", current_release: "0.5.1" }),
        sampleInstallation({ installation_id: "d", current_release: "0.5.0" }),
      ],
      "en",
    );
    expect(buckets.map((b) => [b.label, b.count, b.percent])).toEqual([
      ["v0.5.1", 2, 50],
      ["v0.5.0", 1, 25],
      ["Unreported / awaiting agent", 1, 25],
    ]);
  });

  test("builds the commands for the agent request and the Azure install", () => {
    // The request has to come from the installed agent: its key, its ID, its Hub.
    const target = { subscriptionId: "sub-1", region: "koreacentral", channel: "RELEASE_CANDIDATE" };
    const aks = buildAgentConnectCommand({ ...target, runtime: "aks", resourceGroup: "rg-aks" });
    expect(aks).toContain('kubectl -n fdai exec "$AGENT" -- /usr/local/bin/fdai-agent enroll');
    const aca = buildAgentConnectCommand({ ...target, runtime: "aca", resourceGroup: "rg-aca" });
    expect(aca).toContain("AT=(-g 'rg-aca' --subscription 'sub-1')");
    for (const command of [aks, aca]) {
      expect(command).toContain("--key-file /state/agent-ed25519.pkcs8");
      expect(command).toContain("$(setting FDAI_AGENT_INSTALLATION_ID)");
      expect(command).toContain("$(setting FDAI_AGENT_HUB_URL)");
      expect(command).toContain("--channel RELEASE_CANDIDATE --region koreacentral");
    }
    expect(buildAgentConnectCommand({ ...target, runtime: "aca", resourceGroup: "" })).toContain("'<resource-group>'");

    const deploy = buildAzureDeployCommand({
      runtime: "container-apps",
      database: "managed",
      region: "koreacentral",
      edition: "standard-sre",
      releaseHubUrl: "https://hub.msfdai.com/",
      channel: "RELEASE_CANDIDATE",
      releaseId: "0.5.1",
      dryRun: true,
    });
    expect(deploy).toContain("--runtime aca");
    expect(deploy).toContain("--release-hub-url https://hub.msfdai.com");
    expect(deploy).toContain("--channel RELEASE_CANDIDATE");
    expect(deploy).toContain("--image-tag 0.5.1");
    expect(deploy).toContain("--dry-run");
  });

  test("resolves a single unambiguous operator status per installation row", () => {
    const now = new Date("2026-12-14T12:00:00Z");

    // Unreported installation stays awaiting_agent even when reported_at timestamp exists
    const awaiting = resolveOperatorStatus(
      sampleInstallation({ current_release: null, reported_at: "2026-12-11T09:27:32Z", outcome: "issued" }),
      "ko",
      now,
    );
    expect(awaiting.key).toBe("awaiting_agent");
    expect(awaiting.variant).toBe("mute");
    expect(awaiting.label).toBe("연결 대기");

    // Running & up-to-date
    const running = resolveOperatorStatus(
      sampleInstallation({
        current_release: "0.5.1",
        target_release_id: "0.5.1",
        outcome: "up-to-date",
        health: "healthy",
        reported_at: "2026-12-14T11:50:00Z",
      }),
      "ko",
      now,
    );
    expect(running.key).toBe("running");
    expect(running.variant).toBe("ok");

    // Upgrade pending (plan issued on reported installation)
    const upgradePending = resolveOperatorStatus(
      sampleInstallation({
        current_release: "0.5.0",
        target_release_id: "0.5.1",
        outcome: "issued",
        health: "healthy",
        reported_at: "2026-12-14T11:50:00Z",
      }),
      "en",
      now,
    );
    expect(upgradePending.key).toBe("upgrade_pending");
    expect(upgradePending.variant).toBe("info");

    // Update available (no plan issued yet)
    const updateAvail = resolveOperatorStatus(
      sampleInstallation({
        current_release: "0.5.0",
        target_release_id: "0.5.1",
        outcome: "waiting",
        health: "healthy",
        reported_at: "2026-12-14T11:50:00Z",
      }),
      "en",
      now,
    );
    expect(updateAvail.key).toBe("update_available");

    // Stale report
    const stale = resolveOperatorStatus(
      sampleInstallation({
        current_release: "0.5.1",
        target_release_id: "0.5.1",
        outcome: "up-to-date",
        health: "healthy",
        reported_at: "2026-12-10T00:00:00Z",
      }),
      "en",
      now,
    );
    expect(stale.key).toBe("stale");
    expect(stale.variant).toBe("warn");

    // Unhealthy takes precedence over stale/update
    const attention = resolveOperatorStatus(
      sampleInstallation({
        current_release: "0.5.1",
        target_release_id: "0.5.1",
        outcome: "up-to-date",
        health: "unhealthy",
        reported_at: "2026-12-14T11:50:00Z",
      }),
      "en",
      now,
    );
    expect(attention.key).toBe("attention");
    expect(attention.variant).toBe("fail");

    // Fleet counts aggregate cleanly
    const counts = computeFleetCounts(
      [
        sampleInstallation({ installation_id: "a", current_release: null }),
        sampleInstallation({
          installation_id: "b",
          current_release: "0.5.1",
          target_release_id: "0.5.1",
          outcome: "up-to-date",
          health: "healthy",
          reported_at: "2026-12-14T11:50:00Z",
        }),
        sampleInstallation({
          installation_id: "c",
          current_release: "0.5.0",
          target_release_id: "0.5.1",
          outcome: "issued",
          health: "healthy",
          reported_at: "2026-12-14T11:50:00Z",
        }),
      ],
      now,
    );
    expect(counts).toEqual({ total: 3, running: 1, actionNeeded: 1, awaitingAgent: 1 });
  });
});
