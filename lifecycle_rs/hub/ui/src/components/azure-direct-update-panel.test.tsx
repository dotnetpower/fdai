// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import {
  buildDirectUpdateCliFallback,
  mergeBootstrapDirectInstallations,
  resolveDirectUpdateChannel,
  resolveTargetVersionForChannel,
  runtimeLabel,
  shortImageLabel,
} from "./azure-direct-update-panel";
import { deployPath } from "../router";

describe("AzureDirectUpdatePanel helpers", () => {
  it("merges a completed setup session without duplicating persisted Azure records", () => {
    const merged = mergeBootstrapDirectInstallations([], {
      phase: "ready",
      deployment_ready: true,
      console_url: "https://contoso2-fdai-ca-web-poc.example.azurecontainerapps.io",
      message: "ready",
      guided_profile: {
        region: "koreacentral",
        runtime_platform: "container-apps",
        database_placement: "self-hosted-pg",
        deployment_mode: "public",
        release_hub_url: "https://hub.msfdai.com",
        edition: "lite-observe-alert",
      },
      last_decision: {
        resource_group: "contoso2-fdai-rg-poc",
        region: "koreacentral",
        runtime_platform: "container-apps",
        edition: "lite-observe-alert",
        release_version: "v0.5.6",
        release_channel: "RELEASE",
      },
    });

    expect(merged).toHaveLength(1);
    expect(merged[0]?.resource_group).toBe("contoso2-fdai-rg-poc");
    expect(merged[0]?.runtime).toBe("aca");
    expect(merged[0]?.current_release).toBe("0.5.6");
    expect(runtimeLabel(merged[0]!.runtime)).toBe("ACA");
  });

  it("formats digest-pinned image labels and CLI fallback commands accurately", () => {
    expect(
      shortImageLabel(
        "crtest.azurecr.io/fdai-console-v1@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
      ),
    ).toBe("fdai-console-v1@sha256:0123456789ab…");

    const cli = buildDirectUpdateCliFallback({
      resourceGroup: "contoso2-fdai-rg-poc",
      runtime: "aca",
      releaseHubUrl: "https://hub.msfdai.com",
      channel: "RELEASE",
      targetVersion: "0.5.7",
      selectedComponents: ["core-control-plane", "console-v1"],
      skipMigrations: true,
      subscriptionId: "00000000-0000-0000-0000-000000000001",
    });
    expect(cli).toBe(
      "fdai-hub update-console --resource-group contoso2-fdai-rg-poc --subscription 00000000-0000-0000-0000-000000000001 --runtime aca --hub-url https://hub.msfdai.com --channel RELEASE --version 0.5.7 --only core-control-plane,console-v1 --skip-migrations",
    );
    // Only the public Release Hub has its key built in; another one needs it on the command line.
    expect(buildDirectUpdateCliFallback({
      resourceGroup: "rg-prod",
      runtime: "aca",
      releaseHubUrl: "https://releases.example.com",
      channel: "RELEASE",
      selectedComponents: ["core-control-plane", "operator-service", "console-v1"],
    })).toBe(
      "fdai-hub update-console --resource-group rg-prod --runtime aca --hub-url https://releases.example.com --hub-public-key <RELEASE_HUB_PUBLIC_KEY_B64> --channel RELEASE",
    );
  });

  it("encodes rg query parameter in deployPath", () => {
    expect(
      deployPath({
        mode: "upgrade",
        rg: "contoso2-fdai-rg-poc",
        release: "0.5.7",
        channel: "RELEASE",
      }),
    ).toBe("/deploy?mode=upgrade&release=0.5.7&channel=RELEASE&rg=contoso2-fdai-rg-poc");
  });

  it("drops out-of-channel target versions so the dropdown never renders blank or leaks DEV versions into RELEASE", () => {
    const releaseChannelItems = [
      { id: "0.5.6", channels: ["RELEASE"], platform_tag: "", installed_count: 0, targeted_count: 0, recalled: false },
      { id: "0.5.5", channels: ["RELEASE"], platform_tag: "", installed_count: 0, targeted_count: 0, recalled: false },
    ];
    expect(resolveTargetVersionForChannel("0.5.14", releaseChannelItems)).toBe("");
    expect(resolveTargetVersionForChannel("v0.5.6", releaseChannelItems)).toBe("0.5.6");
    expect(resolveTargetVersionForChannel("", releaseChannelItems)).toBe("");
    expect(resolveDirectUpdateChannel("all", ["RELEASE", "RC"])).toBe("RELEASE");
    expect(resolveDirectUpdateChannel("rc", ["RELEASE", "RC"])).toBe("RC");
  });

  it("normalizes legacy persisted setup records whose workloads field was omitted", () => {
    const merged = mergeBootstrapDirectInstallations(
      [
        {
          resource_group: "rg-setup-without-workloads",
          subscription_id: "sub-1",
          region: "koreacentral",
          runtime: "aca",
          channel: "RELEASE",
          lifecycle_agent_detected: false,
          source: "setup",
          last_seen_at: "2026-12-24T00:00:00Z",
        },
      ],
      null,
    );

    expect(merged).toHaveLength(1);
    expect(merged[0]?.workloads).toEqual([]);
  });
});
