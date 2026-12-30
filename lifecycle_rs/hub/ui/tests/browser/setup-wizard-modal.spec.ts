// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { expect, test, type Page } from "@playwright/test";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";

// The setup wizard as operators open it from the Hub: inside the dialog, from the built bundle.
// `bootstrap.spec.ts` covers the same wizard on its own page, where the page itself scrolls.
const status = {
  phase: "idle", request_id: null, action: null, message: "Local setup is ready for a request.",
  error_code: null, review: null, deployment_ready: false, console_url: null, csrf_token: "fixture-csrf",
  accounts: [{ id: "00000000-0000-0000-0000-000000000001", name: "Test subscription", tenant_id: "test-tenant" }],
  guided_profile: {
    region: "westus3", monthly_cost_ceiling: 1200, artifact_source: "hub", runtime_platform: "container-apps",
    database_placement: "postgres-aca", approval_mode: "continuous", trust_configured: true,
  },
};

async function openWizard(page: Page) {
  await page.route("**/*", async route => {
    const path = new URL(route.request().url()).pathname;
    if (path === "/auth/config") return route.fulfill({ json: { profile: "local-development" } });
    if (path === "/setup/api/status") return route.fulfill({ json: status });
    if (path === "/setup/api/session") return route.fulfill({ json: { authenticated: true } });
    if (path === "/setup/api/naming/preview") {
      return route.fulfill({ json: { valid: true, invalid_count: 0, planned_resources: [], fixed_resources: [] } });
    }
    if (path === "/setup/api/releases") return route.fulfill({ json: { releases: [] } });
    if (path === "/setup/api/logs") return route.fulfill({ json: { entries: [] } });
    if (path === "/setup/api/hub-networks") return route.fulfill({ json: { state: "empty", truncated: false, hub_vnets: [] } });
    if (path.startsWith("/v1/") || path.startsWith("/setup/api/")) {
      return route.fulfill({ status: 404, json: { error: "not_found" } });
    }
    if (path.startsWith("/brand/")) return route.fulfill({ status: 204 });
    const file = path.startsWith("/assets/") ? path : "/index.html";
    return route.fulfill({
      body: await readFile(resolve("dist", `.${file}`)),
      contentType: file.endsWith(".js") ? "text/javascript" : file.endsWith(".css") ? "text/css" : "text/html",
    });
  });
  await page.goto("https://hub.test/");
  // The app names the tab right after it starts to listen for the request to open the wizard.
  await expect(page).toHaveTitle(/ - FDAI Lifecycle Hub$/);
  await page.evaluate(() => window.dispatchEvent(new CustomEvent("fdai:open-setup-wizard", { detail: {} })));
  await expect(page.locator("#wizard-layout")).toHaveAttribute("data-active-step", "2");
  await expect(page.locator(".net-card").first()).toBeVisible();
  // The dialog and the step slide in. Until they rest, their boxes overflow for a moment.
  await page.locator("dialog.lc-setup-modal").evaluate(async dialog => {
    const entering = dialog.getAnimations({ subtree: true })
      .filter(animation => Number.isFinite(animation.effect?.getComputedTiming().endTime));
    await Promise.allSettled(entering.map(animation => animation.finished));
  });
}

// Everything between the dialog and the pane clips its content and must never scroll itself.
const layout = (page: Page) => page.evaluate(() => {
  const dialog = document.querySelector("dialog.lc-setup-modal")!;
  const pane = dialog.querySelector(".step-pane")!;
  const shifted: string[] = [];
  for (let box: Element | null = pane.parentElement; box && dialog.contains(box); box = box.parentElement) {
    if (box.scrollTop !== 0 || box.scrollHeight > box.clientHeight + 1) shifted.push(box.className);
  }
  const gap = dialog.getBoundingClientRect().bottom - dialog.querySelector("#wizard-nav-bar")!.getBoundingClientRect().bottom;
  return { shifted, gap: Math.round(gap) <= 2, paneTop: Math.round(pane.scrollTop) };
});

for (const viewport of [{ width: 1660, height: 1200 }, { width: 1280, height: 720 }]) {
  test(`choosing a card keeps the dialog in place at ${viewport.width}x${viewport.height}`, async ({ page }) => {
    await page.setViewportSize(viewport);
    await openWizard(page);
    for (const value of ["private-backends", "full-private", "private-backends"]) {
      const card = page.locator(`.net-card:has(input[value="${value}"])`);
      await card.scrollIntoViewIfNeeded();
      const before = await layout(page);
      // A real pointer press. `card.click()` scrolls the pane itself when it has to try again.
      const box = (await card.boundingBox())!;
      await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      await expect(card.locator("input")).toBeChecked();
      await page.waitForTimeout(150);
      expect(await layout(page), value).toEqual({ shifted: [], gap: true, paneTop: before.paneTop });
    }
  });
}
