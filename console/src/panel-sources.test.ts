// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { describe, expect, test } from "vitest";

import type { ReadDataSourcesPayload } from "./api-data-sources";
import { resolvePanels } from "./panels";
import { panelSourceAvailability, panelSourceClassification } from "./panel-sources";

const sources: ReadDataSourcesPayload = {
  surface: "read-data-sources",
  sources: [
    {
      key: "state", source: "postgres", routes: ["/kpi"], availability: "available",
      configured: true, reachable: true, authoritative: true, durable: true,
      synthetic: false, reason: null, last_observed_at: null,
    },
    {
      key: "measurement", source: "not-configured", routes: ["/kpi/autonomy", "/finops", "/kpi/promotion-gates"],
      availability: "unavailable", configured: false, reachable: null, authoritative: false,
      durable: null, synthetic: false, reason: "not configured", last_observed_at: null,
    },
  ],
};

describe("panel source availability", () => {
  test("marks a composite dashboard unavailable when one required source is absent", () => {
    expect(panelSourceAvailability("dashboard", sources)).toBe("unavailable");
  });

  test("returns null for a source-independent panel", () => {
    expect(panelSourceAvailability("labs", sources)).toBeNull();
  });

  test("keeps a Operator API panel unknown when no manifest source owns its route", () => {
    expect(panelSourceAvailability("skills", sources)).toBe("unknown");
  });

  test("keeps a composite panel unknown when only some routes have owners", () => {
    const partial: ReadDataSourcesPayload = {
      surface: "read-data-sources",
      sources: [sources.sources[0]!],
    };

    expect(panelSourceAvailability("dashboard", partial)).toBe("unknown");
  });

  test("requires the reporting source for chaos-summary consumers", () => {
    const withReport: ReadDataSourcesPayload = {
      surface: "read-data-sources",
      sources: [
        {
          key: "measurement", source: "postgres", routes: ["/kpi/autonomy", "/detection-coverage"],
          availability: "available", configured: true, reachable: true, authoritative: true,
          durable: true, synthetic: false, reason: null, last_observed_at: null,
        },
        {
          key: "reports", source: "postgres", routes: ["/reports"],
          availability: "available", configured: true, reachable: true, authoritative: true,
          durable: true, synthetic: false, reason: null, last_observed_at: null,
        },
      ],
    };

    expect(panelSourceAvailability("verticals", withReport)).toBe("available");
    expect(panelSourceAvailability("detection-readiness", withReport)).toBe("available");
    expect(panelSourceAvailability("verticals", {
      ...withReport,
      sources: withReport.sources.slice(0, 1),
    })).toBe("unknown");
  });

  test("classifies every registered console panel by source ownership", () => {
    const panels = resolvePanels();
    expect(panels).toHaveLength(63);
    expect(panels.filter((panel) => panelSourceClassification(panel.id) === null))
      .toEqual([]);
    expect(panelSourceClassification("documents")).toBe("separate-client");
    expect(panelSourceClassification("github")).toBe("operator-api");
    expect(panelSourceClassification("settings-diagnostics")).toBe("operator-api");
    expect(panelSourceClassification("settings-environment")).toBe("operator-api");
    expect(panelSourceClassification("gpu")).toBe("operator-api");
  });

  test("keeps Alert quality unknown without its own source and unavailable when that source is held", () => {
    expect(panelSourceAvailability("alert-quality", sources)).toBe("unknown");
    const held: ReadDataSourcesPayload = {
      surface: "read-data-sources",
      sources: [{
        key: "alert-noise-governance", source: "alert-noise-governance",
        routes: ["/alert-quality"], availability: "unavailable", configured: true,
        reachable: null, authoritative: true, durable: true, synthetic: false,
        reason: "runtime unavailable", last_observed_at: null,
      }],
    };
    expect(panelSourceAvailability("alert-quality", held)).toBe("unavailable");
  });

  test("keeps Cost Governance and LLM cost on independent sources", () => {
    const independent: ReadDataSourcesPayload = {
      surface: "read-data-sources",
      sources: [
        {
          key: "cost-governance", source: "retained-cost-observation",
          routes: ["/cost-governance/availability"], availability: "unavailable",
          configured: true, reachable: true, authoritative: true, durable: true,
          synthetic: false, reason: "package disabled", last_observed_at: null,
        },
        {
          key: "llm", source: "metering", routes: ["/kpi/llm-cost"],
          availability: "available", configured: true, reachable: true,
          authoritative: true, durable: true, synthetic: false, reason: null,
          last_observed_at: null,
        },
      ],
    };
    expect(panelSourceAvailability("cost-governance", independent)).toBe("unavailable");
    expect(panelSourceAvailability("llm-cost", independent)).toBe("available");
  });
});
