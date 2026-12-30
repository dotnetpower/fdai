// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { expect, test, type Page, type Route } from "@playwright/test";

function inventory(count = 600) {
  return {
    snapshot_id: "example-snapshot-1", snapshot_at: "2026-09-05T03:00:00Z",
    source: "browser-test-fixture", observation_kind: "OBSERVED", freshness: "fresh",
    active_view: "example-workload", truncated: false, cursor: "revision-not-pagination",
    coverage_gaps: [], realtime: { pending_changes: 0 },
    resources: [
      { id: "sub-a", name: "Example subscription A", type: "subscription", status: "unknown" },
      { id: "sub-b", name: "Example subscription B", type: "subscription", status: "unknown" },
      { id: "group-a", name: "Application", type: "resource-group", status: "unknown", parent_id: "sub-a" },
      { id: "group-b", name: "Data", type: "resource-group", status: "unknown", parent_id: "sub-b" },
      ...Array.from({ length: count }, (_, index) => ({
        id: `resource-${index}`, name: `Example resource ${String(index).padStart(4, "0")}`,
        type: ["compute.vm", "postgresql", "network.vnet", "unmapped.example"][index % 4],
        status: ["running", "stopped", "Succeeded", "healthy", "deallocated", "starting"][index % 6],
        parent_id: index % 2 ? "group-b" : "group-a",
      })),
    ],
  };
}

function recordedPage(input: unknown, cursor: string | null = null) {
  const graph = input as ReturnType<typeof inventory>;
  const rawResources = graph.resources;
  const raw = Array.isArray(rawResources) ? rawResources.filter((resource) =>
    !["subscription", "resource-group", "authorization.role-assignment"].includes(resource.type ?? "")) : [];
  const offset = cursor ? Number(cursor.replace("fixture-", "")) : 0;
  const values = raw.slice(offset, offset + 500);
  const next = offset + values.length < raw.length ? `fixture-${offset + values.length}` : null;
  const fact = (value: string | null, source_path: string | null) => ({
    value, source_path, observed_at: value ? graph.snapshot_at : null,
    recorded_at: value ? graph.snapshot_at : null,
    freshness: value ? graph.freshness : "unknown", completeness: value ? 1 : null, conflicts: [],
    reason: value ? null : "state_not_recorded",
  });
  return {
    schema_version: "1.0.0", source_generation: graph.snapshot_id, source_cutoff: graph.snapshot_at,
    ontology_generation: graph.snapshot_id,
    ontology_manifest_digest: `sha256:${"c".repeat(64)}`,
    invalidation_watermark: 42,
    source_kind: "inventory_snapshot_resource",
    ontology_release_digest: `sha256:${"a".repeat(64)}`,
    resources: !Array.isArray(rawResources) ? null : values.map((row) => ({
      id: row.id, object_type: "Resource", resource_type: row.type, name: row.name, location: null,
      resource_group: "parent_id" in row && row.parent_id === "group-a" ? "Application" : "Data",
      subscription_id: "parent_id" in row && row.parent_id === "group-a" ? "sub-a" : "sub-b",
      status: row.status, last_seen: graph.snapshot_at, selected: false,
      states: {
        schema_version: "1.0.0",
        operational: fact(row.status && !["unknown", "Succeeded"].includes(row.status) ? row.status : null,
          row.status && !["unknown", "Succeeded"].includes(row.status) ? "properties.runningStatus" : null),
        provisioning: fact(row.status === "Succeeded" ? row.status : null, row.status === "Succeeded" ? "properties.provisioningState" : null),
        availability: fact(null, null),
      },
    })),
    total_count: raw.length, next_cursor: next, complete: next === null,
    execution_authority: false, mutation_authority: false,
  };
}

async function json(route: Route, payload: unknown, status = 200) {
  await route.fulfill({ status, contentType: "application/json", body: JSON.stringify(payload) });
}

async function installApi(page: Page, graph: () => unknown = inventory) {
  const requests: string[] = [];
  const handle = async (route: Route) => {
    if (route.request().resourceType() === "document") { await route.continue(); return; }
    const path = new URL(route.request().url()).pathname.replace(/^\/api/, "");
    const replayCursor = path === "/ontology/instances/stream"
      ? route.request().headers()["last-event-id"] ?? "none"
      : null;
    requests.push(`${route.request().method()} ${path}${replayCursor === null ? "" : ` ${replayCursor}`}`);
    if (path === "/system/data-sources") return json(route, {
      surface: "read-data-sources",
      sources: [{
        key: "inventory", source: "browser-test-fixture", routes: ["/ontology/instances/states"],
        availability: "available", configured: true, reachable: true,
        authoritative: true, durable: false, synthetic: true, reason: null, last_observed_at: "2026-09-05T03:00:00Z",
      }],
    });
    if (path === "/ontology/instances/states") return json(route, recordedPage(graph(), new URL(route.request().url()).searchParams.get("cursor")));
    if (path === "/kpi") return json(route, {
      event_count: 30, shadow_share: 1, enforce_share: 0, hil_pending: 0,
      by_action_kind: { evaluate: 30 }, by_outcome: { success: 30 }, by_tier: { T0: 30 },
      last_recorded_at: "2026-09-05T03:00:00Z",
    });
    return json(route, { detail: "Not configured in this browser test" }, 404);
  };
  await page.route("**/api/**", handle);
  await page.route("**/system/data-sources", handle);
  await page.route("**/ontology/instances/states*", handle);
  await page.route("**/kpi", handle);
  await page.route("**/kpi/**", handle);
  await page.route("**/cost-governance/**", handle);
  return requests;
}

async function openV2(page: Page) {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto("/resource-dashboard");
  await expect(page.locator(".dv2-summary")).toBeVisible();
}

test.describe("Native Dashboard v2", () => {
  test.beforeEach(({}, testInfo) => {
    test.skip(testInfo.project.name !== "desktop-chromium", "Desktop gate precedes constrained and touch scenarios.");
  });

  for (const outcome of ["success", "failure"] as const) {
    test(`waits for authenticated epoch reset snapshot ${outcome}`, async ({ page }) => {
      await page.clock.install();
      await installApi(page, () => inventory(6));
      const cursors: string[] = [];
      const epoch = "b".repeat(32);
      let snapshotReads = 0;
      let releaseRead: () => void = () => undefined;
      const rereadAllowed = new Promise<void>((resolve) => { releaseRead = resolve; });
      await page.route("**/ontology/instances/states*", async (route) => {
        snapshotReads += 1;
        if (snapshotReads === 2) {
          await rereadAllowed;
          if (outcome === "failure") return json(route, { error: { message: "unavailable" } }, 503);
        }
        return json(route, recordedPage(inventory(snapshotReads > 1 ? 7 : 6)));
      });
      await page.route("**/ontology/instances/stream*", async (route) => {
        expect(new URL(route.request().url()).searchParams.get("cursor_version")).toBe("2");
        cursors.push(route.request().headers()["last-event-id"] ?? "none");
        const event = { schema_version: "2.0.0", epoch, watermark: 1, reset_required: true,
          observation_count: 1, observed_at: "2026-09-05T03:00:00Z", recorded_at: "2026-09-05T03:00:00Z",
          complete: false, execution_authority: false, mutation_authority: false };
        await route.fulfill({ contentType: "text/event-stream", body: cursors.length === 1
          ? `id: ${epoch}:1\nevent: inventory.invalidated\ndata: ${JSON.stringify(event)}\n\n`
          : ": heartbeat\n\n" });
      });
      await openV2(page);
      await expect.poll(() => snapshotReads).toBe(2);
      expect(cursors).toEqual(["42"]);
      releaseRead();
      if (outcome === "success") {
        await expect.poll(() => cursors.length).toBe(2);
        expect(cursors[1]).toBe(`${epoch}:1`);
        await expect(page.locator(".dv2-summary strong").first()).toHaveText("7");
      } else {
        await page.clock.fastForward(30_000);
        expect(cursors).toEqual(["42"]);
      }
    });
  }

  test("automatically recovers an initially missing ontology projection", async ({ page }, testInfo) => {
    const requests = await installApi(page, () => inventory(6));
    let available = false;
    await page.route("**/ontology/instances/states*", route => available
      ? json(route, recordedPage(inventory(6)))
      : json(route, { error: { status: 409, message: "ontology_generation_changed", reason: "ontology_projection_missing" } }, 409));
    await page.goto("/resource-dashboard?locale=en");
    await expect(page.getByText("Waiting for a consistent inventory and ontology snapshot.")).toBeVisible();
    await expect(page.locator(".loading-skeleton")).toBeVisible();
    await expect(page.getByRole("alert")).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Refresh snapshot", exact: true })).toBeDisabled();
    await page.screenshot({ path: testInfo.outputPath("dashboard-recovery-waiting.png") });
    available = true;
    await expect(page.locator(".dv2-summary strong").first()).toHaveText("6");
    await expect(page.getByText("Waiting for a consistent inventory and ontology snapshot.")).toHaveCount(0);
    expect(requests.every(request => request.startsWith("GET "))).toBe(true);
  });

  test("stops recovery on a release mismatch without hiding the deployment boundary", async ({ page }, testInfo) => {
    await page.clock.install();
    await installApi(page);
    let reads = 0;
    await page.route("**/ontology/instances/states*", route => {
      reads += 1;
      return json(route, { error: { status: 409, message: "ontology_generation_changed", reason: "ontology_release_mismatch" } }, 409);
    });
    await page.goto("/resource-dashboard?locale=ko");
    await expect(page.getByText("인벤토리와 API의 온톨로지 릴리스가 달라 자동 재시도를 중단했습니다. 배포 버전을 맞춰야 합니다.")).toBeVisible();
    await expect(page.getByRole("link", { name: "진단 보기", exact: true })).toBeVisible();
    await page.clock.fastForward(360_000);
    expect(reads).toBe(1);
    await page.setViewportSize({ width: 390, height: 844 });
    expect(await page.locator("main").evaluate(element => element.scrollWidth <= element.clientWidth)).toBe(true);
    await page.screenshot({ path: testInfo.outputPath("dashboard-recovery-release-mobile.png") });
  });

  test("stops exhausted initial recovery until an explicit retry", async ({ page }) => {
    await page.clock.install();
    await installApi(page);
    let available = false;
    let reads = 0;
    await page.route("**/ontology/instances/states*", route => {
      reads += 1;
      return available ? json(route, recordedPage(inventory(6)))
        : json(route, { error: { status: 409, message: "ontology_generation_changed", reason: "ontology_generation_pending" } }, 409);
    });
    await page.goto("/resource-dashboard?locale=en");
    await expect(page.getByText("Waiting for a consistent inventory and ontology snapshot.")).toBeVisible();
    await page.clock.fastForward(180_000);
    await expect(page.getByText("Resource synchronization has not converged. Automatic retries have stopped; check the inventory projection in Diagnostics.")).toBeVisible();
    const stoppedCount = reads;
    await page.evaluate(() => window.dispatchEvent(new Event("fdai:ontology-invalidated")));
    await page.clock.fastForward(360_000);
    expect(reads).toBe(stoppedCount);
    available = true;
    await page.getByRole("button", { name: "Refresh snapshot", exact: true }).click();
    await expect(page.locator(".dv2-summary strong").first()).toHaveText("6");
  });

  test("retains only the last complete snapshot while a new generation recovers", async ({ page }) => {
    await installApi(page, () => inventory(6));
    await openV2(page);
    let available = false;
    await page.route("**/ontology/instances/states*", route => available
      ? json(route, recordedPage({ ...inventory(8), snapshot_id: "example-snapshot-2" }))
      : json(route, { error: { status: 409, message: "ontology_generation_changed", reason: "ontology_generation_pending" } }, 409));
    await page.getByRole("button", { name: "Refresh snapshot", exact: true }).click();
    await expect(page.getByText("A newer inventory generation is still being projected. Showing the last complete snapshot.")).toBeVisible();
    await expect(page.locator(".dv2-summary strong").first()).toHaveText("6");
    await expect(page.locator(".dv2-coverage")).toContainText("example-snapshot-1");
    await expect(page.getByRole("alert")).toHaveCount(0);
    available = true;
    await expect(page.locator(".dv2-summary strong").first()).toHaveText("8");
    await expect(page.locator(".dv2-coverage")).toContainText("example-snapshot-2");
  });

  test("retains Overview and navigates to an independent resource route", async ({ page }, testInfo) => {
    const requests = await installApi(page);
    await openV2(page);
    await expect.poll(() => requests).toContain("GET /ontology/instances/stream 42");
    await expect(page.locator(".page-header-title")).toContainText("Resource dashboard");
    await expect(page.getByRole("button", { name: "Resource state", exact: true })).toHaveAttribute("aria-pressed", "true");
    await expect(page.locator(".dv2-snapshot-card .dv2-summary")).toBeVisible();
    await expect(page.locator(".dv2-summary strong")).toHaveText(["600", "500", "100", "0", "0", "100"]);
    await expect(page.locator(".dv2-summary a").filter({ hasText: "Needs review" }))
      .toHaveAttribute("href", "/resource-dashboard?state=unknown&lens=resource");
    await expect(page.locator(".dv2-scope")).toContainText("Immutable inventory snapshot");
    await page.locator(".activity-bar").getByRole("button", { name: "Overview", exact: true }).hover();
    await expect(page.getByRole("tooltip")).toContainText("Overview");
    await page.keyboard.press("Escape");
    await expect(page.locator(".dv2-coverage")).toContainText("inventory_snapshot_resource");
    await expect(page.locator(".dv2-coverage")).toContainText("Unknown causes");
    expect(await page.locator(".dashboard-v2-map-cell").count()).toBeGreaterThan(200);
    expect(await page.locator(".dashboard-v2-map-cell").count()).toBeLessThanOrEqual(476);
    await expect(page.locator(".dashboard-v2-map-cell[data-resource-id='resource-0']"))
      .toHaveAttribute("data-tone", "active");
    await expect(page.locator(".dashboard-v2-map-cell[data-resource-id='resource-1']"))
      .toHaveAttribute("data-tone", "negative");
    await expect(page.locator(".dashboard-v2-map-cell[data-resource-id='resource-2']"))
      .toHaveAttribute("data-tone", "attention");
    await expect(page.locator(".dashboard-v2-map-cell[data-resource-id='resource-0'] .dashboard-v2-map-axis"))
      .toHaveText("O");
    await expect(page.locator(".dashboard-v2-map-cell[data-resource-id='resource-1'] .dashboard-v2-map-axis"))
      .toHaveText("O");
    const contrastByTheme = await page.locator(".dashboard-v2-map").evaluate((map) => {
      const rgb = (value: string): number[] => {
        const values = (value.match(/[\d.]+/g) ?? []).slice(0, 3).map(Number);
        return value.startsWith("color(srgb") ? values.map((item) => item * 255) : values;
      };
      const luminance = (values: number[]): number => values.map((item) => {
        const channel = item / 255;
        return channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
      }).reduce((total, item, index) => total + item * [0.2126, 0.7152, 0.0722][index]!, 0);
      const contrast = (foreground: string, background: string): number => {
        const values = [luminance(rgb(foreground)), luminance(rgb(background))]
          .sort((left, right) => right - left);
        return (values[0]! + 0.05) / (values[1]! + 0.05);
      };
      const collect = () => ["active", "negative", "neutral"].map((tone) => {
        const cell = map.querySelector(`.dashboard-v2-map-cell[data-tone="${tone}"]`)!;
        const symbol = cell.querySelector(".dashboard-v2-map-symbol")!;
        const surface = cell.querySelector(".dashboard-v2-map-surface")!;
        return contrast(getComputedStyle(symbol).fill, getComputedStyle(surface).fill);
      });
      const root = document.documentElement;
      const previous = root.getAttribute("data-theme");
      root.setAttribute("data-theme", "light");
      const light = collect();
      root.setAttribute("data-theme", "dark");
      const dark = collect();
      if (previous === null) root.removeAttribute("data-theme");
      else root.setAttribute("data-theme", previous);
      return { light, dark };
    });
    expect(contrastByTheme.light.every((ratio) => ratio >= 4.5), JSON.stringify(contrastByTheme)).toBe(true);
    expect(contrastByTheme.dark.every((ratio) => ratio >= 4.5), JSON.stringify(contrastByTheme)).toBe(true);
    expect(await page.locator(".dashboard-v2-map").evaluate((element) => element.scrollWidth <= element.clientWidth)).toBe(true);
    const desktopLayout = await page.locator(".dv2-workspace").evaluate((workspace) => {
      const resource = workspace.querySelector(".dv2-resource-panel")!.getBoundingClientRect();
      const attention = workspace.querySelector(".dv2-side")!.getBoundingClientRect();
      const coverage = workspace.querySelector(".dv2-coverage")!.getBoundingClientRect();
      return {
        attentionFollowsResource: attention.left > resource.left,
        coverageBelowResource: coverage.top > resource.top,
        coverageAlignedWithResource: Math.abs(coverage.left - resource.left) < 1,
      };
    });
    expect(desktopLayout).toEqual({
      attentionFollowsResource: true,
      coverageBelowResource: true,
      coverageAlignedWithResource: true,
    });
    const attentionCard = page.locator(".dv2-attention-card").first();
    const attentionLink = attentionCard.getByRole("link");
    const attentionName = await attentionLink.innerText();
    const attentionResource = inventory().resources.find((resource) => resource.name === attentionName);
    expect(attentionResource).toBeDefined();
    await expect(attentionLink).toHaveAttribute(
      "href", `/ontology?view=instances&instance=${attentionResource!.id}`,
    );
    await expect(attentionCard.locator(".dv2-attention-actions button").first()).toBeVisible();
    await page.screenshot({ path: testInfo.outputPath("dashboard-v2-desktop.png") });
    await page.locator(".dv2-summary a").nth(1).click();
    await expect(page.locator(".dv2-meta")).toContainText("500 match filters");
    await expect(page.locator(".dv2-table-wrap")).toBeVisible();
    await page.getByRole("link", { name: "Overview dashboard", exact: true }).click();
    await expect(page).toHaveURL(/\/overview$/);
    await expect(page.locator(".overview-page")).toBeVisible();
    await expect(page.locator(".dashboard-v2-page")).toHaveCount(0);
    await page.goBack();
    await expect(page.locator(".dashboard-v2-page")).toBeVisible();
    await page.getByRole("button", { name: "Overview", exact: true }).last().click();
    await expect(page.locator(".navigation-explorer").getByRole("link", { name: "Resource dashboard", exact: true })).toHaveCount(0);
    await expect(page.locator(".navigation-explorer").getByRole("link", { name: "Dashboard", exact: true })).toBeVisible();
    await page.goto("/resource-dashboard?state=unknown");
    await expect(page.locator(".dv2-meta")).toContainText("100 match filters");
  });

  test("filters received records and preserves exact selection across lenses, pages and unknown availability", async ({ page }) => {
    const requests = await installApi(page);
    await openV2(page);
    const originalIds = await page.locator(".dashboard-v2-map-cell").evaluateAll((nodes) => nodes.map((node) => node.getAttribute("data-resource-id")));
    const cell = page.locator(".dashboard-v2-map-cell").first();
    await cell.scrollIntoViewIfNeeded();
    const before = await page.locator("main").evaluate((element) => ({ main: element.scrollTop, page: scrollY }));
    await cell.click();
    await expect(cell).toBeFocused();
    await expect(page.locator(".dv2-inspector h3")).toHaveText("Example resource 0000");
    expect(await page.locator("main").evaluate((element) => ({ main: element.scrollTop, page: scrollY }))).toEqual(before);
    await page.locator(".dv2-inspector > details > summary").click();
    const evidence = await page.locator(".dv2-inspector pre").innerText();
    await page.getByRole("button", { name: "Next page", exact: true }).click();
    await expect(page.locator(".dv2-inspector")).toContainText("outside the current filters");
    expect(await page.locator(".dv2-inspector pre").innerText()).toBe(evidence);
    await page.getByRole("button", { name: "Previous page", exact: true }).click();
    expect(await page.locator(".dashboard-v2-map-cell").evaluateAll((nodes) => nodes.map((node) => node.getAttribute("data-resource-id")))).toEqual(originalIds);
    await page.getByRole("button", { name: "Availability", exact: true }).click();
    await expect(page.locator(".dv2-resource-panel")).toContainText("Only explicitly recorded availability");
    expect(await page.locator(".dashboard-v2-map-cell").evaluateAll((nodes) => nodes.every((node) => node.getAttribute("data-state") === "unknown"))).toBe(true);
    await page.getByRole("button", { name: "Clear selection", exact: true }).click();
    await page.getByRole("button", { name: "List", exact: true }).click();
    const picker = page.getByRole("combobox", { name: "Type", exact: true });
    await picker.fill("vm");
    await page.getByRole("option").filter({ hasText: "compute.vm" }).click();
    await expect(page.locator(".dv2-meta")).toContainText("150 match filters");
    await picker.fill("postgres");
    await page.locator(".page-header-title").click();
    await expect(picker).toHaveAttribute("aria-expanded", "false");
    await picker.focus();
    await expect(picker).toHaveAttribute("aria-expanded", "false");
    await expect(page.locator(".dv2-meta")).toContainText("150 match filters");
    await page.getByRole("button", { name: "Clear filters", exact: true }).click();
    await page.getByRole("searchbox", { name: "Find resource" }).fill("Example resource 0599");
    await expect(page.locator(".dv2-table-wrap tbody tr")).toHaveCount(1);
    await page.locator(".dv2-table-wrap tbody button").click();
    await expect(page.locator(".dv2-inspector a")).toHaveAttribute("href", "/ontology?view=instances&instance=resource-599");
    expect(requests.filter((entry) => entry.includes("ontology/instances/states"))).toEqual(["GET /ontology/instances/states", "GET /ontology/instances/states"]);
    expect(requests.every((entry) => entry.startsWith("GET "))).toBe(true);
  });

  test("supports hover, keyboard navigation and zero-result type selection without new reads", async ({ page }, testInfo) => {
    await installApi(page);
    await openV2(page);
    const cell = page.locator(".dashboard-v2-map-cell").first();
    await cell.hover();
    const tip = page.getByRole("tooltip");
    await expect(tip).toContainText("Example resource 0000");
    await expect(tip).toContainText("Snapshot recorded at");
    await tip.hover();
    await page.waitForTimeout(100);
    await expect(tip).toBeVisible();
    await page.screenshot({ path: testInfo.outputPath("dashboard-v2-hover.png") });
    await page.keyboard.press("Escape");
    await expect(tip).toHaveCount(0);
    await cell.focus();
    await page.keyboard.press("End");
    await expect(page.locator(".dashboard-v2-map-cell").last()).toBeFocused();
    await expect(page.locator(".dashboard-v2-map-cell[tabindex='0']")).toHaveCount(1);
    await page.keyboard.press("Enter");
    await expect(page.locator(".dv2-inspector")).toBeVisible();
    await page.getByRole("button", { name: "Groups", exact: true }).click();
    await page.getByRole("button", { name: "Application / 300", exact: true }).click();
    await expect(page.locator(".dv2-meta")).toContainText("300 match filters");
    await page.getByRole("searchbox", { name: "Find resource" }).fill("does-not-exist");
    await expect(page.locator(".dv2-resource-panel")).toContainText("No matching resource records");
    await expect(page.locator(".dv2-inspector")).toBeVisible();
    await expect(page.locator(".dv2-inspector")).toContainText("outside the current filters");
  });

  test("retains stale recorded facts and rejects malformed query results", async ({ page }) => {
    let payload: unknown = { ...inventory(6), freshness: "stale", truncated: true, coverage_gaps: ["source_limit"] };
    await installApi(page, () => payload);
    await openV2(page);
    await expect(page.locator(".dv2-summary strong")).toHaveText(["6", "0", "1", "0", "0", "1"]);
    await page.locator(".dashboard-v2-map-cell").first().click();
    await expect(page.locator(".recorded-state-facts")).toContainText("Stale");
    payload = { ...inventory(6), resources: null };
    await page.getByRole("button", { name: "Refresh snapshot", exact: true }).click();
    await expect(page.locator(".state-error")).toBeVisible();
    await expect(page.locator(".dv2-summary")).toHaveCount(0);
    payload = inventory(0);
    await page.getByRole("button", { name: "Refresh snapshot", exact: true }).click();
    await expect(page.locator(".dv2-summary strong")).toHaveText(["0", "0", "0", "0", "0", "0"]);
    await expect(page.locator(".dv2-attention")).toContainText("not an all-clear");
  });

  test("shows an immediate skeleton and source-unavailable state rather than synthetic fallback", async ({ page }) => {
    await installApi(page);
    let release: (() => void) | undefined;
    const gate = new Promise<void>((resolve) => { release = resolve; });
    await page.route("**/ontology/instances/states*", async (route) => {
      await gate;
      await json(route, {
        error: {
          status: 503,
          message: "authoritative Operator projection is unavailable",
        },
      }, 503);
    });
    await page.goto("/resource-dashboard");
    await expect(page.locator(".dashboard-v2-page .loading-skeleton")).toBeVisible();
    await expect(page.locator(".dv2-summary")).toHaveCount(0);
    release!();
    await expect(page.getByText("The inventory projection is not available.", { exact: false })).toBeVisible();
    await expect(page.locator(".dashboard-v2-map-cell")).toHaveCount(0);
  });

  test("bounds a 10000-record projection and searches beyond the displayed page", async ({ page }) => {
    const payload = inventory(10000);
    const requests = await installApi(page, () => payload);
    await openV2(page);
    expect(await page.locator(".dashboard-v2-map-cell").count()).toBeLessThanOrEqual(476);
    await expect(page.locator(".dv2-summary strong").first()).toHaveText("10,000");
    await page.getByRole("searchbox", { name: "Find resource" }).fill("Example resource 9999");
    await expect(page.locator(".dashboard-v2-map-cell")).toHaveCount(1);
    await page.locator(".dashboard-v2-map-cell").click();
    await expect(page.locator(".dv2-inspector h3")).toHaveText("Example resource 9999");
    expect(requests.filter((entry) => entry === "GET /ontology/instances/states")).toHaveLength(20);
    await page.getByRole("button", { name: "Refresh snapshot", exact: true }).click();
    await expect.poll(
      () => requests.filter((entry) => entry === "GET /ontology/instances/states").length,
    ).toBe(40);
    await expect(page.locator(".dv2-summary")).toBeVisible();
    await expect(page.locator(".dv2-inspector h3")).toHaveText("Example resource 9999");
  });

  test("uses real producer provenance and excludes role assignments from counts and type suggestions", async ({ page }) => {
    const payload = inventory(6);
    await installApi(page, () => ({
      ...payload, observation_kind: "observed",
      resources: [...payload.resources, { id: "example-assignment", name: "Example assignment", type: "authorization.role-assignment", status: "unknown" }],
    }));
    await openV2(page);
    await expect(page.locator(".dv2-summary strong")).toHaveText(["6", "5", "1", "0", "0", "1"]);
    await expect(page.locator(".dv2-coverage")).toContainText("Authorization and scope-container records are excluded");
    const input = page.getByRole("combobox", { name: "Type", exact: true });
    await input.fill("role-assignment");
    await expect(page.locator(".searchable-select-empty")).toBeVisible();
    await page.keyboard.press("Escape");
    await page.locator(".dashboard-v2-map-cell[data-resource-id='resource-0']").click();
    await expect(page.locator(".dv2-inspector")).toContainText("running");
    await page.locator(".dashboard-v2-map-cell[data-resource-id='resource-2']").click();
    await expect(page.locator(".dv2-inspector [data-state-axis='provisioning']")).toContainText("Succeeded");
    await page.getByRole("button", { name: "List", exact: true }).click();
    await expect(page.locator(".dv2-table-wrap tbody tr")).toHaveCount(6);
    await expect(page.locator(".dv2-table-wrap")).not.toContainText("role-assignment");
  });

  test("keeps native type suggestions dismissed after restored focus or cancelled IME input", async ({ page }) => {
    await installApi(page);
    await openV2(page);
    const input = page.getByRole("combobox", { name: "Type", exact: true });
    await input.fill("vm");
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Enter");
    await expect(page.locator(".dv2-meta")).toContainText("150 match filters");
    await input.fill("post");
    await input.dispatchEvent("compositionstart");
    await page.locator(".page-header-title").click();
    await input.dispatchEvent("compositionend");
    await input.evaluate((element) => element.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertCompositionText" })));
    await input.focus();
    await expect(input).toHaveAttribute("aria-expanded", "false");
    await page.keyboard.press("ArrowDown");
    await expect(input).toHaveAttribute("aria-expanded", "true");
    await input.dispatchEvent("compositionstart");
    await input.evaluate((element: HTMLInputElement) => { element.value = "postgres"; });
    await input.dispatchEvent("compositionend");
    await expect(page.getByRole("option").filter({ hasText: "postgresql" })).toHaveCount(1);
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Enter");
    await expect(page.locator(".dv2-meta")).toContainText("150 match filters");
  });

  test("does not apply a late inventory response after leaving and reopening the route", async ({ page }) => {
    await installApi(page);
    let release: (() => void) | undefined;
    let finish: (() => void) | undefined;
    const pending = new Promise<void>((resolve) => { release = resolve; });
    const finished = new Promise<void>((resolve) => { finish = resolve; });
    let call = 0;
    await page.route("**/ontology/instances/states*", async (route) => {
      call += 1;
      if (call === 1) {
        await pending;
        await json(route, recordedPage(inventory(12)));
        finish!();
      } else await json(route, recordedPage({ ...inventory(6), snapshot_id: "example-snapshot-2" }));
    });
    await page.goto("/resource-dashboard");
    await expect(page.locator(".dashboard-v2-page .loading-skeleton")).toBeVisible();
    await page.getByRole("link", { name: "Overview dashboard", exact: true }).click();
    await expect(page.locator(".overview-page")).toBeVisible();
    await page.goBack();
    await expect(page.locator(".dv2-summary strong").first()).toHaveText("6");
    release!();
    await finished;
    await expect(page.locator(".dv2-summary strong").first()).toHaveText("6");
    await expect(page.locator(".dv2-coverage")).toContainText("example-snapshot-2");
  });

  test("supports constrained desktop, mobile taps, long names and Korean navigation", async ({ page, browser }, testInfo) => {
    await installApi(page);
    await openV2(page);
    await page.setViewportSize({ width: 993, height: 641 });
    await page.locator(".dv2-resource-panel").scrollIntoViewIfNeeded();
    expect(await page.locator("main").evaluate((element) => element.scrollWidth <= element.clientWidth)).toBe(true);
    await page.screenshot({ path: testInfo.outputPath("dashboard-v2-constrained.png") });
    const touch = await browser.newContext({ viewport: { width: 390, height: 844 }, hasTouch: true });
    const mobile = await touch.newPage();
    try {
      await installApi(mobile);
      await mobile.goto("/resource-dashboard?locale=ko");
      await expect(mobile.locator(".page-header-title")).toContainText("리소스 대시보드");
      await expect(mobile.locator(".dv2-snapshot-card .dv2-summary a")).toHaveCount(6);
      await expect(mobile.getByRole("button", { name: "조밀하게", exact: true })).toBeDisabled();
      await expect(mobile.locator(".dashboard-v2-map-cell")).toHaveCount(48);
      await mobile.screenshot({ path: testInfo.outputPath("dashboard-v2-mobile-overview.png") });
      const input = mobile.getByRole("combobox", { name: "유형", exact: true });
      await input.tap();
      await input.fill("vm");
      await mobile.getByRole("option").filter({ hasText: "compute.vm" }).tap();
      await expect(input).toHaveAttribute("aria-expanded", "false");
      const first = mobile.locator(".dashboard-v2-map-cell").first();
      await first.scrollIntoViewIfNeeded();
      const before = await mobile.locator("main").evaluate((element) => element.scrollTop);
      await first.tap();
      expect(await mobile.locator("main").evaluate((element) => element.scrollTop)).toBe(before);
      await expect(mobile.locator(".dv2-inspector")).toBeVisible();
      await expect(mobile.getByRole("tooltip")).toHaveCount(0);
      await mobile.screenshot({ path: testInfo.outputPath("dashboard-v2-mobile.png") });
      await mobile.locator(".dv2-inspector h3").evaluate((element) => {
        element.textContent = "긴 리소스 이름 / " + "long-resource-name".repeat(10);
      });
      expect(await mobile.locator(".dv2-inspector").evaluate((element) => element.scrollWidth <= element.clientWidth)).toBe(true);
      expect(await mobile.locator("main").evaluate((element) => element.scrollWidth <= element.clientWidth)).toBe(true);
      expect(await mobile.locator(".dv2-snapshot-card").evaluate((element) => element.scrollWidth <= element.clientWidth)).toBe(true);
      const box = await first.boundingBox();
      expect(box!.width).toBeGreaterThanOrEqual(44);
      expect(box!.height).toBeGreaterThanOrEqual(44);
      await mobile.screenshot({ path: testInfo.outputPath("dashboard-v2-mobile-long-name.png") });
      await mobile.getByRole("button", { name: "선택 해제", exact: true }).tap();
      await expect(mobile.locator(".dv2-inspector")).toHaveCount(0);
    } finally { await touch.close(); }
    await page.setViewportSize({ width: 1440, height: 900 });
    expect(await page.locator(".dashboard-v2-map").evaluate((element) => element.scrollWidth <= element.clientWidth)).toBe(true);
    await page.evaluate(() => localStorage.setItem("fdai:console:theme", "dark"));
    await page.reload();
    await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
    await expect(page.locator(".dv2-summary")).toBeVisible();
    await page.screenshot({ path: testInfo.outputPath("dashboard-v2-dark.png") });
  });

  test("surfaces representative state tones on single-axis N and - cells and list rows", async ({ page }) => {
    await installApi(page);
    const observedAt = "2026-09-05T03:00:00Z";
    const fact = (value: string | null, source_path: string | null, reason: string | null = null) => ({
      value,
      source_path,
      observed_at: value ? observedAt : null,
      recorded_at: value ? observedAt : null,
      freshness: value ? "fresh" : "unknown",
      completeness: value ? 1 : null,
      conflicts: [],
      reason,
    });
    await page.route("**/ontology/instances/states*", async (route) => {
      await json(route, {
        schema_version: "1.0.0",
        source_generation: "example-snapshot-1",
        source_cutoff: observedAt,
        ontology_generation: "example-snapshot-1",
        ontology_manifest_digest: `sha256:${"c".repeat(64)}`,
        invalidation_watermark: 42,
        source_kind: "inventory_snapshot_resource",
        ontology_release_digest: `sha256:${"a".repeat(64)}`,
        resources: [
          {
            id: "dns-link-1",
            object_type: "Resource",
            resource_type: "network.private-dns-zone-link",
            name: "dns-link-1",
            location: "global",
            resource_group: "Application",
            subscription_id: "sub-a",
            status: "Completed",
            last_seen: observedAt,
            selected: false,
            states: {
              schema_version: "1.0.0",
              operational: fact("Completed", "properties.virtualNetworkLinkState"),
              provisioning: fact("Succeeded", "properties.provisioningState"),
              availability: fact(null, null, "provider_availability_state_not_exposed"),
            },
          },
          {
            id: "pe-disconnected-1",
            object_type: "Resource",
            resource_type: "network.private-endpoint",
            name: "pe-disconnected-1",
            location: "westus3",
            resource_group: "Application",
            subscription_id: "sub-a",
            status: "Disconnected",
            last_seen: observedAt,
            selected: false,
            states: {
              schema_version: "1.0.0",
              operational: fact("Disconnected", "properties.privateLinkServiceConnections.privateLinkServiceConnectionState.status"),
              provisioning: fact("Succeeded", "properties.provisioningState"),
              availability: fact(null, null, "provider_availability_state_not_exposed"),
            },
          },
          {
            id: "vmss-unknown-avail-1",
            object_type: "Resource",
            resource_type: "compute.vm-scale-set",
            name: "vmss-unknown-avail-1",
            location: "westus3",
            resource_group: "Application",
            subscription_id: "sub-a",
            status: null,
            last_seen: observedAt,
            selected: false,
            states: {
              schema_version: "1.0.0",
              operational: fact(null, null, "state_not_applicable"),
              provisioning: fact("Succeeded", "properties.provisioningState"),
              availability: fact("Unknown", "availabilityState"),
            },
          },
        ],
        total_count: 3,
        next_cursor: null,
        complete: true,
        execution_authority: false,
        mutation_authority: false,
      });
    });

    await openV2(page);
    await expect(page.locator(".dashboard-v2-map-cell[data-resource-id='dns-link-1']"))
      .toHaveAttribute("data-state", "completed");
    await expect(page.locator(".dashboard-v2-map-cell[data-resource-id='dns-link-1']"))
      .toHaveAttribute("data-tone", "active");
    await expect(page.locator(".dashboard-v2-map-cell[data-resource-id='pe-disconnected-1']"))
      .toHaveAttribute("data-state", "disconnected");
    await expect(page.locator(".dashboard-v2-map-cell[data-resource-id='pe-disconnected-1']"))
      .toHaveAttribute("data-tone", "negative");
    await expect(page.locator(".dashboard-v2-map-cell[data-resource-id='vmss-unknown-avail-1']"))
      .toHaveAttribute("data-state", "succeeded");
    await expect(page.locator(".dashboard-v2-map-cell[data-resource-id='vmss-unknown-avail-1'] .dashboard-v2-map-axis"))
      .toHaveText("P");

    await page.getByRole("button", { name: "Availability", exact: true }).click();
    await expect(page.locator(".dashboard-v2-map-cell[data-resource-id='dns-link-1']"))
      .toHaveAttribute("data-state", "not-provided");
    await expect(page.locator(".dashboard-v2-map-cell[data-resource-id='dns-link-1']"))
      .toHaveAttribute("data-fallback-tone", "active");
    await expect(page.locator(".dashboard-v2-map-cell[data-resource-id='pe-disconnected-1']"))
      .toHaveAttribute("data-fallback-tone", "negative");
    await expect(page.locator(".dashboard-v2-map-cell[data-resource-id='dns-link-1'] .dashboard-v2-map-axis"))
      .toHaveText("O");

    const legendChipPaddings = await page.locator(".dv2-legend .dv2-state").evaluateAll((nodes) =>
      nodes.map((node) => {
        const rect = node.getBoundingClientRect();
        const range = document.createRange();
        range.selectNodeContents(node);
        const textRect = range.getBoundingClientRect();
        return {
          left: textRect.left - rect.left,
          right: rect.right - textRect.right,
        };
      }),
    );
    expect(legendChipPaddings.every((item) => item.left >= 10 && item.right >= 10)).toBe(true);

    const comfortableCell = await page.locator(".dashboard-v2-map-cell[data-resource-id='dns-link-1']").evaluate((cell) => {
      const sym = cell.querySelector(".dashboard-v2-map-symbol")!.getBoundingClientRect();
      const name = cell.querySelector(".dashboard-v2-map-name")!.getBoundingClientRect();
      const axis = cell.querySelector(".dashboard-v2-map-axis")!;
      return {
        symNameGap: name.top - sym.bottom,
        axisFill: getComputedStyle(axis).fill,
      };
    });
    expect(comfortableCell.symNameGap).toBeGreaterThanOrEqual(2);
    expect(comfortableCell.axisFill).not.toBe("rgb(255, 255, 255)");

    await page.getByRole("button", { name: "List", exact: true }).click();
    await expect(page.locator(".dv2-table-wrap tbody tr").first().locator(".dv2-cell-states .dv2-state")).toHaveCount(2);

    await page.getByRole("button", { name: "Groups", exact: true }).click();
    await expect(page.locator(".dv2-groups .dv2-state")).toHaveText([
      /\? Needs review 1/,
      /N Not provided 2/,
    ]);
  });
});
