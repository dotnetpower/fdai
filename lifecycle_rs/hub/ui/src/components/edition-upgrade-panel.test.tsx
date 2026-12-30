// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, it } from "vitest";
import type { EditionUpgradeCandidate, EditionUpgradeReadiness } from "../api";
import {
  buildCliUpgradeCommands,
  canSubmitEditionUpgrade,
  labelForEdition,
} from "./edition-upgrade-panel";

function makeCandidate(overrides: Partial<EditionUpgradeCandidate> = {}): EditionUpgradeCandidate {
  return {
    from_edition: "lite-observe-alert",
    to_edition: "full-enterprise",
    from_panel_count: 23,
    to_panel_count: 74,
    added_panels: ["cost-governance", "documents", "hil-queue"],
    removed_panels: [],
    requires_entitlement: true,
    managed_db_recommended: true,
    required_workloads: [
      "core-control-plane",
      "operator-service",
      "console-v1",
      "isolated-executor",
      "document-ingestion-api",
      "document-processing-worker",
    ],
    missing_workloads: [
      "isolated-executor",
      "document-ingestion-api",
      "document-processing-worker",
    ],
    requires_executor_identity: true,
    topology_ready: false,
    is_current: false,
    ready_for_direct_upgrade: false,
    ...overrides,
  };
}

function makeReadiness(overrides: Partial<EditionUpgradeReadiness> = {}): EditionUpgradeReadiness {
  return {
    installation_id: "site-lite-01",
    current_edition: "lite-observe-alert",
    effective_current_edition: "lite-observe-alert",
    desired_edition: null,
    approved_target_edition: null,
    database_mode: "self-hosted",
    managed_db_warning: true,
    entitlement_status: "lite-free",
    entitlement_staged: false,
    entitlement_handoff: null,
    agent_enrolled: true,
    runtime: "aca",
    release_hub_url: "https://hub.msfdai.com",
    open_plan: null,
    candidates: [makeCandidate()],
    ...overrides,
  };
}

describe("EditionUpgradePanel logic", () => {
  it("fails closed until both entitlement and exact installation ID confirmation are satisfied", () => {
    const data = makeReadiness();
    const candidate = makeCandidate();

    // Missing carrier and wrong confirmation -> blocked
    expect(
      canSubmitEditionUpgrade({
        installationId: "site-lite-01",
        selectedCandidate: candidate,
        data,
        carrierB64: "",
        allowTrialWatermark: false,
        confirmation: "wrong",
        submitting: false,
      }),
    ).toBe(false);

    // Exact confirmation but no entitlement/watermark -> still blocked
    expect(
      canSubmitEditionUpgrade({
        installationId: "site-lite-01",
        selectedCandidate: candidate,
        data,
        carrierB64: "",
        allowTrialWatermark: false,
        confirmation: "site-lite-01",
        submitting: false,
      }),
    ).toBe(false);

    // Inline carrier + exact confirmation -> allowed
    expect(
      canSubmitEditionUpgrade({
        installationId: "site-lite-01",
        selectedCandidate: candidate,
        data,
        carrierB64: "c2lnbmVkLWNhcnJpZXI=",
        allowTrialWatermark: false,
        confirmation: "site-lite-01",
        submitting: false,
      }),
    ).toBe(true);

    // Explicit watermark acknowledgement + exact confirmation -> allowed
    expect(
      canSubmitEditionUpgrade({
        installationId: "site-lite-01",
        selectedCandidate: candidate,
        data,
        carrierB64: "",
        allowTrialWatermark: true,
        confirmation: "site-lite-01",
        submitting: false,
      }),
    ).toBe(true);

    // Already-current edition -> blocked
    expect(
      canSubmitEditionUpgrade({
        installationId: "site-lite-01",
        selectedCandidate: makeCandidate({ is_current: true }),
        data: makeReadiness({ entitlement_staged: true }),
        carrierB64: "",
        allowTrialWatermark: false,
        confirmation: "site-lite-01",
        submitting: false,
      }),
    ).toBe(false);
  });

  it("generates dynamic AKS and custom Release Hub CLI commands", () => {
    const cmds = buildCliUpgradeCommands({
      targetEdition: "standard-sre",
      runtime: "aks",
      releaseHubUrl: "https://releases.contoso.internal",
    });
    expect(cmds.migrateDbCmd).toContain("--runtime aks");
    expect(cmds.expandTopologyCmd).toContain("--edition standard-sre --runtime aks");
    expect(cmds.inPlaceCliCmd).toContain("--upgrade-edition standard-sre");
    expect(cmds.inPlaceCliCmd).toContain("--runtime aks");
    expect(cmds.inPlaceCliCmd).toContain("--release-hub-url https://releases.contoso.internal");
  });

  it("localizes edition labels in English and Korean", () => {
    expect(labelForEdition("lite-observe-alert", "en")).toContain("Lite");
    expect(labelForEdition("full-enterprise", "ko")).toContain("Full Enterprise");
    expect(labelForEdition(null, "ko")).toContain("Lite");
  });
});
