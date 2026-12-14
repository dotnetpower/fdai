import { describe, expect, test } from "vitest";
import type { InstallationSummary } from "./api";
import {
  buildAgentEnrollCommand,
  buildAzureDeployCommand,
  computeVersionDistribution,
  resolveLifecycleStage,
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

  test("builds deterministic CLI commands for enrollment and Azure bootstrap", () => {
    const enroll = buildAgentEnrollCommand({
      hubOrigin: "https://lifecycle.example.com/",
      installationId: "inst-kr-rc",
      channel: "RELEASE_CANDIDATE",
      region: "koreacentral",
    });
    expect(enroll).toContain("fdai-agent enroll");
    expect(enroll).toContain("--hub-url https://lifecycle.example.com");
    expect(enroll).toContain("--installation-id inst-kr-rc");
    expect(enroll).toContain("--channel RELEASE_CANDIDATE");

    const enrollSrc = buildAgentEnrollCommand({
      hubOrigin: "http://127.0.0.1:8021",
      installationId: "inst-dev-01",
      channel: "DEV",
      region: "koreacentral",
      fromSource: true,
      dryRun: true,
    });
    expect(enrollSrc).toContain("cargo run -p fdai-agent -- enroll");
    expect(enrollSrc).toContain("--dry-run");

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
});
