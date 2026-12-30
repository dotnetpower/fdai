// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { readFileSync } from "node:fs";

import { describe, expect, test } from "vitest";
import {
  dashboardOriginalHref,
  dashboardResourceHref,
  dashboardSummaryHref,
} from "./dashboard-v2";

const source = readFileSync(new URL("./dashboard-v2.tsx", import.meta.url), "utf8");
const styles = readFileSync(new URL("./dashboard-v2.css", import.meta.url), "utf8");

describe("Dashboard v2 refresh presentation", () => {
  test("keeps the completed view while an explicit refresh reports progress", () => {
    expect(source).toContain("const [refreshInFlight, setRefreshInFlight]");
    expect(source).toContain('disabled={state.status === "loading" || refreshInFlight}');
    expect(source).toContain('role="status">{t("refreshing")}');
    expect(source).toContain("<DashboardBody snapshot={snapshot} />");
    expect(source).not.toContain("<DashboardBody key={revision}");
    expect(source).toContain('if (!hasServing && lens === "serving")');
    expect(source).toContain("intervalMs: DASHBOARD_V2_REFRESH_INTERVAL_MS");
    expect(source).toContain("DASHBOARD_V2_REFRESH_INTERVAL_MS = 300_000");
    expect(source).toContain("enabled: streamSnapshot !== null");
    expect(source).toContain("String(streamSnapshot.invalidationWatermark)");
  });

  test("keeps each state count inside its wrapping legend chip", () => {
    expect(source).toContain('text={`${stateText(key)} ${number(count)}`}');
    expect(styles).toMatch(/\.dv2-legend button \{[^}]*max-width: 100%/s);
    expect(styles).toMatch(/\.dv2-legend button:has\(\.dv2-state\) \{[^}]*padding: 0/s);
    expect(styles).toMatch(/\.dv2-legend \.dv2-state \{[^}]*padding: 4px 12px[^}]*white-space: normal/s);
  });

  test("presents scope provenance and summary counts as a compact desktop strip", () => {
    expect(source).toContain('class="dv2-scope-heading"');
    expect(source).toContain('class="dv2-snapshot-meta"');
    expect(source).toContain('class="dv2-scope-boundary"');
    expect(source).toContain("replaceRouteState(href)");
    expect(dashboardSummaryHref("unknown", "resource", new URLSearchParams("data=sample")))
      .toBe("/resource-dashboard?data=sample&state=unknown&lens=resource");
    expect(dashboardSummaryHref("known", "operation", new URLSearchParams()))
      .toBe("/resource-dashboard?state=known");
    expect(dashboardOriginalHref(new URLSearchParams("data=sample")))
      .toBe("/overview?data=sample");
    expect(dashboardResourceHref({ id: "res-1" } as never, new URLSearchParams("data=sample")))
      .toBe("/ontology?view=instances&instance=res-1&data=sample");
    expect(styles).toMatch(/\.dv2-summary \{[^}]*grid-template-columns: repeat\(7,/s);
    expect(styles).toMatch(/\.dv2-summary a \{[^}]*min-height: 58px/s);
  });
});
