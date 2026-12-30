// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { expect, test, type Page } from "@playwright/test";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";

// The first page answers one question: how do I start, or where do I continue? The way in must be
// visible without scrolling, on a phone too.

const stages = ["providers_rg", "acr_images", "identities_rbac", "database", "entra_app", "runtime_infra", "db_migrations", "workloads_verify"]
  .map(id => ({ id, status: "pending" }));
const idle = { phase: "idle", deployment_ready: false, console_url: null, message: "", guided_profile: {}, detected_accounts: [{ principal: "operator@contoso.example", tenant_id: "11111111-1111-1111-1111-111111111111", is_default: true }] };
const execution = (over: object) => ({
  status: "running", dry_run: false, resource_group: "fabrikam-rg", started_at: new Date().toISOString(),
  current_stage: "runtime_infra", stage_timings: stages, ...over,
});
const environment = (resource_group: string, current_release: string, channel = "RELEASE", runtime = "aca") => ({
  resource_group, subscription_id: "sub-1", region: "koreacentral", runtime, channel, current_release,
  console_url: "https://console.example.com/", workloads: [], lifecycle_agent_detected: false, source: "setup", last_seen_at: "",
});

async function open(page: Page, options: { bootstrap?: object; environments?: object[]; htmlLang?: string } = {}) {
  let bootstrap: object = options.bootstrap ?? idle;
  let environments = options.environments ?? [];
  await page.route("https://hub.test/**", async route => {
    const path = new URL(route.request().url()).pathname;
    if (path === "/auth/config") return route.fulfill({ json: { profile: "local-development" } });
    if (path === "/v1/installations") return route.fulfill({ json: { installations: [] } });
    if (path === "/v1/azure-installations") return route.fulfill({ json: { installations: environments } });
    if (path === "/v1/azure-installations/discover") {
      environments = [environment("contoso-rg", "0.6.104")];
      return route.fulfill({ json: { installations: environments, discovered_count: 1, subscription_id: "sub-1" } });
    }
    if (path === "/setup/api/status") return route.fulfill({ json: bootstrap });
    if (path === "/v1/setup/status") return route.fulfill({ json: {
      ready: true, hub_key_id: "hubkey-0000000000000000", remote_mode: false, bootstrap_setup_available: true,
      enrolled_count: 0, pending_count: 0, catalog_configured: false, accepted_catalog_revision: null,
      accepted_catalog_expires_at: null, accepted_release_count: 0, release_hub_endpoint: "https://releases.example.com", storage_backend: "file",
    } });
    if (path === "/v1/release-hub/catalog") return route.fulfill({ json: {
      endpoint: "https://releases.example.com", releases: [{ id: "0.6.104", state: "published" }], release_count: 1,
      release_channels: { "0.6.104": ["RELEASE"] }, channels: { RELEASE: "0.6.104" },
    } });
    if (path.startsWith("/v1/") || path.startsWith("/setup/")) return route.fulfill({ status: 404, json: { error: "not_found" } });
    const file = path.startsWith("/assets/") || path.startsWith("/brand/") ? path : "/index.html";
    let body: string | Buffer = await readFile(resolve("dist", `.${file}`));
    if (file === "/index.html" && options.htmlLang) body = body.toString().replace('<html lang="en"', `<html lang="${options.htmlLang}"`);
    return route.fulfill({ body, contentType: file.endsWith(".js") ? "text/javascript" : file.endsWith(".css") ? "text/css"
      : file.endsWith(".svg") ? "image/svg+xml" : file.endsWith(".png") ? "image/png" : "text/html" });
  });
  await page.goto("https://hub.test/");
  await expect(page.locator(".lc-paths")).toBeVisible();
  return { set: (next: object) => { bootstrap = next; } };
}

test("the first installation starts without scrolling, on a phone too", async ({ page }) => {
  for (const size of [{ width: 1440, height: 900 }, { width: 390, height: 844 }, { width: 320, height: 640 }]) {
    await page.setViewportSize(size);
    await open(page);
    const start = page.getByRole("link", { name: "Start installation", exact: true });
    await expect(start).toBeInViewport({ ratio: 1 });
    await expect(page.locator("main .btn.primary")).toHaveCount(1);
    await expect(page.getByRole("list", { name: "Before you start" })).toContainText("operator@contoso.example");
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await page.unrouteAll({ behavior: "wait" });
  }
});

test("a page with room shows how FDAI works, and remembers when it is hidden", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await open(page);
  const guide = page.getByRole("region", { name: "How FDAI Lifecycle Hub works", exact: true });
  await expect(guide).toHaveCount(0);

  await page.setViewportSize({ width: 1440, height: 900 });
  await page.reload();
  await expect(guide).toBeVisible();
  // The guide fills the space below the start; it does not push the page past one screen.
  expect(await page.evaluate(() => document.documentElement.scrollHeight <= innerHeight)).toBe(true);
  await page.getByRole("button", { name: "Hide how FDAI works", exact: true }).click();
  await page.reload();
  await expect(page.getByRole("button", { name: "Show how FDAI works", exact: true })).toBeVisible();
  await expect(guide).toHaveCount(0);
});

test("a long list keeps the guide closed", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await open(page, { environments: ["a", "b", "c", "d"].map(name => environment(`contoso-${name}`, "0.6.104")) });
  await expect(page.getByRole("button", { name: "Show how FDAI works", exact: true })).toHaveAttribute("aria-expanded", "false");
});

test("an FDAI that is found in Azure replaces the first-installation page", async ({ page }) => {
  await open(page);
  await page.getByRole("button", { name: "Find an installed FDAI", exact: true }).click();
  await expect(page.getByRole("list", { name: "FDAI installed in Azure" }).getByRole("listitem")).toHaveCount(1);
  await expect(page.getByRole("heading", { name: "Installations", exact: true })).toBeVisible();
  await expect(page.getByRole("link", { name: "New installation", exact: true })).toBeInViewport({ ratio: 1 });
});

test("each environment offers an update only when its channel has a newer version", async ({ page }) => {
  await open(page, { environments: [
    environment("contoso-prd", "0.6.104"), environment("contoso-stg", "0.6.99"), environment("contoso-dev", "0.6.99", "DEV", "aks"),
  ] });
  const row = (name: string) => page.getByRole("listitem").filter({ hasText: name });
  await expect(row("contoso-prd")).toContainText("v0.6.104 · Latest");
  await expect(row("contoso-prd").getByRole("link", { name: "Update", exact: true })).toHaveCount(0);
  await expect(row("contoso-stg")).toContainText("v0.6.99 → v0.6.104");
  await expect(row("contoso-stg").getByRole("link", { name: "Update", exact: true })).toHaveAttribute("href", /rg=contoso-stg/);
  // The Hub sees no DEV version, so it does not claim that 0.6.99 is the latest one.
  await expect(row("contoso-dev")).toContainText("Update check unavailable");
  await expect(row("contoso-dev")).not.toContainText("Latest");

  const more = page.getByRole("button", { name: "More for contoso-dev", exact: true });
  await more.click();
  await expect(row("contoso-dev").getByRole("link", { name: "Connect AKS agent", exact: true })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(row("contoso-dev").getByRole("link", { name: "Change version", exact: true })).toHaveCount(0);
  await expect(more).toBeFocused();
});

test("an open installation leads the page and is followed until it stops", async ({ page }) => {
  await page.clock.install();
  const hub = await open(page, {
    environments: [environment("contoso-prd", "0.6.104")],
    bootstrap: { ...idle, phase: "working", request_id: "r", execution: execution({}) },
  });
  const banner = page.locator(".lc-session");
  await expect(banner).toContainText("Installing fabrikam-rg");
  await expect(banner).toContainText("Stage 6 of 8 · Network & runtime");
  // The wizard holds one installation, so a second start is not offered beside it.
  await expect(page.getByRole("link", { name: "New installation", exact: true })).toHaveCount(0);
  await expect(banner.getByRole("link", { name: "View progress", exact: true })).toHaveAttribute("href", "/setup?lang=en");

  hub.set({ ...idle, phase: "interrupted", request_id: "r", execution: execution({ status: "failed", failed_stage: "db_migrations", current_stage: null }) });
  await page.clock.runFor(6_000);
  await expect(banner).toContainText("Installation of fabrikam-rg stopped");
  await expect(banner.getByRole("link", { name: "Continue", exact: true })).toBeVisible();
});

test("the page opens in the Hub's own language until the operator picks another", async ({ page }) => {
  await open(page, { htmlLang: "ko" });
  await expect(page.getByRole("heading", { name: "Azure에 FDAI 설치", exact: true })).toBeVisible();
  await page.getByRole("button", { name: "EN", exact: true }).click();
  await page.reload();
  await expect(page.getByRole("heading", { name: "Install FDAI in Azure", exact: true })).toBeVisible();
});
