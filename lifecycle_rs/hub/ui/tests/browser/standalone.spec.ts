// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { expect, test } from "@playwright/test";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";

const scenarios = [
  { name: "ready", health: "ok", ready: "ok" },
  { name: "not-ready", health: "ok", ready: "http-error" },
  { name: "health-network-failure", health: "network", ready: "ok" },
  { name: "health-invalid-json", health: "invalid-json", ready: "ok" },
  { name: "health-timeout", health: "timeout", ready: "ok" },
  { name: "health-unavailable", health: "http-error", ready: "ok" },
  { name: "readiness-network-failure", health: "ok", ready: "network" },
  { name: "readiness-invalid-json", health: "ok", ready: "invalid-json" },
  { name: "readiness-timeout", health: "ok", ready: "timeout" },
] as const;

for (const product of ["lifecycle", "release"]) {
  for (const scenario of scenarios) {
    test(`${product} independent UI ${scenario.name}`, async ({ page }) => {
      await page.setViewportSize({ width: 1440, height: 900 });
      const directory = product === "lifecycle" ? resolve("dist") :
        resolve("../../release-hub/ui/dist");
      const requests: string[] = [];
      await page.route("**/*", async route => {
        const url = new URL(route.request().url());
        requests.push(url.pathname);
        expect(url.origin).toBe("https://hub.test");
        expect(url.pathname.startsWith("/v1")).toBe(false);
        if (url.pathname === "/auth/config") {
          return route.fulfill({ json: {
            profile: "remote-unconfigured", product, origin: "https://hub.test",
            management: "unavailable", reason: "operator_auth_not_configured",
          } });
        }
        if (url.pathname === "/healthz" || url.pathname === "/readyz") {
          const outcome = url.pathname === "/healthz" ? scenario.health : scenario.ready;
          if (outcome === "network") return route.abort("connectionfailed");
          if (outcome === "timeout") return;
          if (outcome === "invalid-json") return route.fulfill({
            body: "{", contentType: "application/json",
          });
          return route.fulfill({
            status: outcome === "ok" ? 200 : 503,
            json: { status: url.pathname === "/healthz" ? "ok" : "ready" },
          });
        }
        const file = url.pathname.startsWith("/assets/") ? url.pathname : "/index.html";
        return route.fulfill({
          body: await readFile(resolve(directory, `.${file}`)),
          contentType: file.endsWith(".js") ? "text/javascript" :
            file.endsWith(".css") ? "text/css" : "text/html",
        });
      });
      await page.goto("https://hub.test/");
      await expect(page.getByRole("heading", { name: product === "release" ?
        "FDAI Release Hub" : "FDAI Lifecycle Hub" })).toBeVisible();
      await expect(page.getByRole("status")).toContainText(
        scenario.ready === "ok" ? "Database schema ready" : "Database readiness unavailable",
        { timeout: 10_000 });
      await expect(page.getByRole("status")).toContainText(
        scenario.health === "ok" ? "API process responding" : "API health unavailable",
        { timeout: 10_000 });
      await expect(page.getByText("Management APIs are unavailable.", { exact: false })).toBeVisible();
      await expect(page.getByRole("button", { name: /sign in/i })).toHaveCount(0);
      expect(requests).toContain("/healthz");
      expect(requests).toContain("/readyz");
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
      for (const width of [993, 390]) {
        await page.setViewportSize({ width, height: 844 });
        await expect(page.getByRole("status")).toBeVisible();
        expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
      }
    });
  }
}

for (const mode of ["local-development", "remote"] as const) {
  test(`Release Hub customer installations in ${mode} mode`, async ({ page }) => {
    const local = mode === "local-development";
    const origin = local ? "http://127.0.0.1:8022" : "https://hub.test";
    const registryRequests: string[] = [];
    let localSessions = 0;
    await page.route("**/*", async route => {
      const request = route.request();
      const url = new URL(request.url());
      expect(url.origin).toBe(origin);
      if (url.pathname === "/auth/config") {
        return route.fulfill({ json: { profile: "local-development" } });
      }
      if (url.pathname === "/v1/auth/session") {
        return route.fulfill({ json: { signed_in: false, workstation_accounts: [] } });
      }
      if (url.pathname === "/v1/catalog") {
        return route.fulfill({ json: {
          revision: 1, updated_at: "2026-01-01T00:00:00Z", expires_at: "2026-01-02T00:00:00Z",
          expired: false, mode, key_id: "example", releases: [], channels: {}, events: [],
        } });
      }
      if (url.pathname === "/v1/customer-installations") {
        registryRequests.push(`${request.method()} ${url.search}`);
        return route.fulfill({ status: 503, json: { error: "Registry unavailable." } });
      }
      if (url.pathname === "/v1/customer-installations/storage/session") {
        localSessions += 1;
        return route.fulfill({ json: { session_token: "example-capability" } });
      }
      if (url.pathname === "/v1/installation-reports") {
        expect(request.method()).toBe("GET");
        expect(request.headers()["authorization"]).toBe(local ? "Bearer example-capability" : undefined);
        const offset = Number(url.searchParams.get("offset"));
        return route.fulfill({ json: {
          schema_version: "fdai.release.installation-reports.v1", source_origin: "https://hub.msfdai.com", total: 21,
          cause_meanings: { N21: ["알림 전송: 알림 채널이 멈춤", "Alert delivery: an alert channel stopped"] },
          reports: Array.from({ length: offset === 0 ? 20 : 1 }, (_, index) => ({
            installation_key: (offset + index).toString(16).padStart(8, "0").padEnd(64, "0"),
            subscription_id: "11111111-2222-3333-4444-555555555555", release_version: `0.6.${100 - offset - index}`,
            region: "koreacentral", operation: index === 0 ? "update" : "install",
            first_reported_at: "2026-12-01T00:00:00Z", last_reported_at: "2026-12-28T00:00:00Z",
            ...[{ status: { code: "H1-0.6.99-2-N21.U1-MX", code_at: "2026-12-28T00:00:00Z", unread_at: "" } },
              { status: { code: "H1-0.6.98-0-OK-7K", code_at: "2026-12-20T00:00:00Z", unread_at: "2026-12-28T00:00:00Z" } },
              { status: { code: "", code_at: "", unread_at: "2026-12-28T00:00:00Z", unread_reason: "stopped" } },
              { operation: "update", status: { code: "H1-0.6.97-1-U1-7K", code_at: "2026-12-28T00:02:00Z", unread_at: "" },
                status_before: { code: "", code_at: "", unread_at: "2026-12-27T23:52:00Z", unread_reason: "unsupported", release_version: "0.6.90" } }][index],
          })),
        } });
      }
      if (url.pathname === "/v1/customer-installations/storage") {
        // Only the loopback Hub issues a local capability; a remote Hub reads with the operator session.
        expect(request.headers()["authorization"]).toBe(local ? "Bearer example-capability" : undefined);
        return route.fulfill({ json: {
          schema_version: "fdai.release.installation-storage.v1",
          source_origin: "https://hub.msfdai.com", storage_backend: "blob",
          revision: 4, etag: "example-etag", has_more: false,
          installations: [{
            installation_id: "example-installation", customer_principal: "example",
            allowed_stencil_ids: ["lite"], allowed_channels: ["DEV"],
            registered_at: "2026-01-01T00:00:00Z", expires_at: "2027-01-01T00:00:00Z",
          }],
        } });
      }
      const file = url.pathname.startsWith("/assets/") ? url.pathname : "/index.html";
      return route.fulfill({
        body: await readFile(resolve("../../release-hub/ui/dist", `.${file}`)),
        contentType: file.endsWith(".js") ? "text/javascript" :
          file.endsWith(".css") ? "text/css" : "text/html",
      });
    });

    await page.goto(`${origin}/#/customer-installations`);
    await expect(page.getByRole("heading", { name: "Customer installations" })).toBeVisible();
    // Without serials to show, the environments are what the page opens with, on both kinds of Hub.
    const reported = page.locator(".request-table").first();
    await expect(page.getByRole("heading", { name: "Installed environments (21)" })).toBeVisible();
    await expect(reported.getByRole("row")).toHaveCount(21);
    const rows = reported.getByRole("row");
    await expect(rows.nth(1)).toContainText(/0\.6\.100Problem.*Alert delivery: an alert channel stopped.*1 checks without a result.*koreacentral.*Update/);
    await expect(rows.nth(2)).toContainText(/Healthy.*Could not be read/);
    await expect(rows.nth(3)).toContainText(/0\.6\.98The app was stopped/);
    await expect(rows.nth(4)).toContainText(/0\.6\.97Attention.*Before the updateVersion 0\.6\.90 does not report its state/);
    await expect(rows.nth(5)).toContainText("Not received yet");
    const pages = page.getByRole("navigation", { name: "Installed environment pages" });
    await pages.getByRole("button", { name: "Next" }).click();
    await expect(reported.getByRole("row", { name: /0\.6\.80/ })).toBeVisible();
    await expect(pages.getByRole("button", { name: "Next" })).toBeDisabled();
    const registryRefresh = page.locator(".page-head").getByRole("button", { name: "Refresh", exact: true });
    if (local) {
      await expect(page.getByText("Local UI, production data", { exact: true })).toBeVisible();
      await expect(page.getByRole("status").filter({ hasText: "https://hub.msfdai.com / Blob" })).toBeVisible();
      await expect(page.getByRole("row", { name: /example-installation/ })).toBeVisible();
      await expect(registryRefresh).toBeEnabled();
      await expect(page.getByRole("link", { name: "Open production customer installations" })).toHaveCount(0);
      await expect(page.getByRole("alert")).toHaveCount(0);
      expect(registryRequests).toEqual([]);
      expect(localSessions).toBeGreaterThanOrEqual(1);
    } else {
      await page.getByRole("tab", { name: "Serials" }).click();
      // Without a named issuer, the screen says so and names the read-only Blob source it shows instead.
      await expect(page.getByText("Serial issuance is off on this Release Hub", { exact: false })).toBeVisible();
      await expect(page.getByRole("status").filter({ hasText: "https://hub.msfdai.com / Blob" })).toBeVisible();
      await expect(page.getByRole("row", { name: /example-installation/ })).toBeVisible();
      await expect(page.getByRole("button", { name: "Issue serial" })).toHaveCount(0);
      await expect(page.getByRole("alert")).toHaveCount(0);
      await expect(registryRefresh).toBeEnabled();
      expect(registryRequests).toEqual(["GET ?offset=0"]);
      expect(localSessions).toBe(0);
    }
  });
}

test("Release Hub issues several serials and shows details beside the list", async ({ page }) => {
  const origin = "https://hub.test";
  const rows = Array.from({ length: 19 }, (_, index) => ({
    installation_id: `ins-${index}`, customer_name: "Example customer", label: `Site ${index}`,
    serial: "AAAA-BBBB-CCCC-DDDD", serial_suffix: "DDDD", issued_at: "2026-01-01T00:00:00Z", expires_at: null,
    claimed_at: "2026-01-02T00:00:00Z" as string | null, revoked_at: null as string | null,
    tenant_id: "11111111-2222-3333-4444-555555555555", subscription_id: "11111111-2222-3333-4444-666666666666",
    release_version: "0.7.1", image_digest: `sha256:${"a".repeat(64)}`,
    observed_at: "2026-01-02T00:00:00Z", received_at: "2026-01-02T00:00:00Z",
  }));
  let issued = 0;
  await page.route("**/*", async route => {
    const request = route.request();
    const { pathname } = new URL(request.url());
    if (pathname === "/auth/config") return route.fulfill({ json: { profile: "local-development" } });
    if (pathname === "/v1/auth/session") return route.fulfill({ json: { signed_in: false, workstation_accounts: [] } });
    if (pathname === "/v1/catalog") {
      return route.fulfill({ json: {
        revision: 1, updated_at: "2026-01-01T00:00:00Z", expires_at: "2026-01-02T00:00:00Z",
        expired: false, mode: "remote", key_id: "example", releases: [], channels: {}, events: [],
      } });
    }
    if (pathname === "/v1/installation-reports") {
      return route.fulfill({ json: {
        schema_version: "fdai.release.installation-reports.v1", source_origin: "https://hub.msfdai.com", total: 0, cause_meanings: {}, reports: [],
      } });
    }
    if (pathname.endsWith("/observations")) return route.fulfill({ json: [rows[0]] });
    if (pathname.endsWith("/revoke")) {
      rows.find(row => pathname.includes(`/${row.installation_id}/`))!.revoked_at = "2026-01-03T00:00:00Z";
      return route.fulfill({ json: {} });
    }
    if (pathname === "/v1/customer-installations") {
      if (request.method() === "GET") return route.fulfill({ json: rows });
      issued += 1;
      const serial = `EEEE-FFFF-GGGG-222${issued + 1}`;
      rows.unshift({ ...rows[0]!, ...request.postDataJSON(), installation_id: `new-${issued}`, serial, claimed_at: null });
      return route.fulfill({ status: 201, json: { installation_id: `new-${issued}`, serial } });
    }
    const file = pathname.startsWith("/assets/") ? pathname : "/index.html";
    return route.fulfill({
      body: await readFile(resolve("../../release-hub/ui/dist", `.${file}`)),
      contentType: file.endsWith(".js") ? "text/javascript" : file.endsWith(".css") ? "text/css" : "text/html",
    });
  });
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.goto(`${origin}/#/customer-installations`);

  // The button works again after each serial, and the customer stays filled in.
  const issue = page.getByRole("button", { name: "Issue serial" });
  await expect(issue).toBeInViewport();
  await issue.click();
  const dialog = page.getByRole("dialog", { name: "Issue serial" });
  await dialog.getByLabel("Customer").fill("New customer");
  await dialog.getByLabel("Installation label").fill("First");
  await dialog.getByRole("button", { name: "Issue", exact: true }).click();
  await expect(dialog.getByText("EEEE-FFFF-GGGG-2222")).toBeVisible();
  await dialog.getByRole("button", { name: "Issue another" }).click();
  await expect(dialog.getByLabel("Customer")).toHaveValue("New customer");
  await expect(dialog.getByLabel("Installation label")).toBeFocused();
  await page.keyboard.type("Second");
  await page.keyboard.press("Enter");
  await expect(dialog.getByText("EEEE-FFFF-GGGG-2223")).toBeVisible();
  await dialog.getByRole("button", { name: "Done" }).click();
  await expect(issue).toBeEnabled();
  await expect(issue).toBeFocused();

  // Details and actions open beside the list, wherever the row is.
  const last = page.getByRole("row", { name: /Site 17/ });
  await last.scrollIntoViewIfNeeded();
  const scrolled = await page.evaluate(() => window.scrollY);
  await last.getByRole("cell").nth(4).click();
  const drawer = page.getByRole("dialog", { name: "Serial details" });
  await expect(drawer.getByRole("heading", { name: "Example customer" })).toBeInViewport();
  await expect(drawer.getByRole("listitem")).toContainText("0.7.1");
  await drawer.getByRole("button", { name: "Deliver entitlement" }).click();
  await expect(drawer.getByRole("heading", { name: "Deliver entitlement" })).toBeInViewport();
  await drawer.getByRole("region", { name: "Deliver entitlement" }).getByRole("button", { name: "Close" }).click();
  // A double click must not confirm by itself.
  await drawer.getByRole("button", { name: "Revoke serial" }).dblclick();
  expect(rows.every(row => row.revoked_at === null)).toBe(true);
  await drawer.getByRole("button", { name: "Revoke serial" }).click();
  await drawer.getByRole("button", { name: "Confirm revoke" }).click();
  await expect(drawer.getByText("Revoked").first()).toBeVisible();
  await expect(drawer.getByRole("button", { name: "Revoke serial" })).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(drawer).toHaveCount(0);
  expect(await page.evaluate(() => window.scrollY)).toBe(scrolled);
  await expect(last).toContainText("Revoked");
  await page.setViewportSize({ width: 390, height: 844 });
  await last.getByRole("button", { name: "Example customer" }).click();
  await expect(drawer.getByRole("button", { name: "Close" })).toBeInViewport();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
});
