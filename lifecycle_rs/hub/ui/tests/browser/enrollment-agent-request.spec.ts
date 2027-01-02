// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { expect, test, type Page } from "@playwright/test";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";

const entities = [{
  entity_id: "core", kind: "workload", managed: false, ownership_gap: "ownership_unproven",
  release_id: "1.4.0", health: "healthy",
}];
const base = {
  installation_id: "nginx-dev", installation_key_id: "installation-0123456789abcdef",
  requested_at: "2026-10-25T09:00:00+00:00", channel: "stable", version_range: ">=1.4.0 <2.0.0",
  region: "korea-central", entities, reported_at: "2026-10-25T08:59:00+00:00", schema_revision: 15,
};

for (const requester of [
  { name: "installation Agent", via: "agent", by: "00000000-0000-0000-0000-000000000000",
    label: "Requested by installation Agent 00000000" },
  { name: "operator", via: "operator", by: "approved-human", label: "Requested by operator" },
] as const) {
  test(`pending enrollment shows it was requested by the ${requester.name}`, async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    const writes: string[] = [];
    const pending = { ...base, requested_by: requester.by, requested_via: requester.via };
    await page.route("https://hub.test/**", async route => {
      const path = new URL(route.request().url()).pathname;
      if (path === "/auth/config") return route.fulfill({ json: { profile: "local-development" } });
      if (path === "/v1/enrollments/bindable") return route.fulfill({ status: 404, json: { error: "not_found" } });
      if (path === "/v1/enrollments/pending") return route.fulfill({ json: { enrollments: [pending] } });
      if (path === "/v1/enrollments/pending/nginx-dev") return route.fulfill({ json: pending });
      if (route.request().method() !== "GET") {
        writes.push(path);
        return route.fulfill({ status: 500, json: { error: "unexpected_write" } });
      }
      const file = path.startsWith("/assets/") ? path : "/index.html";
      return route.fulfill({
        body: await readFile(resolve("dist", `.${file}`)),
        contentType: file.endsWith(".js") ? "text/javascript" :
          file.endsWith(".css") ? "text/css" : "text/html",
      });
    });

    await page.goto("https://hub.test/enrollments");
    await expect(page.getByRole("cell", {
      name: requester.via === "agent" ? "Installation Agent" : "Operator or file", exact: true,
    })).toBeVisible();
    await page.getByRole("link", { name: "nginx-dev" }).click();
    await expect(page.getByText(requester.label)).toBeVisible();
    const accept = page.getByRole("button", { name: "Accept enrollment" });
    await expect(page.getByLabel("Verified key id")).toHaveValue("");
    await expect(accept).toBeDisabled();
    await page.getByLabel("Approver").fill("operator@example.com");
    await expect(accept).toBeDisabled();
    await page.getByLabel("Verified key id").fill("installation-0123456789abcdef");
    await expect(accept).toBeEnabled();
    expect(await page.getByText("cannot accept or reject it").count()).toBe(
      requester.via === "agent" ? 1 : 0,
    );
    expect(writes).toEqual([]);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    for (const width of [993, 390]) {
      await page.setViewportSize({ width, height: 844 });
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    }
  });
}

/** With SHOTS=<folder>, keeps a picture of the page in both languages. */
async function pictures(page: Page, name: string) {
  if (!process.env.SHOTS) return;
  for (const [language, button] of [["ko", "한국어"], ["en", "EN"]]) {
    await page.getByRole("button", { name: button, exact: true }).click();
    await page.screenshot({ path: `${process.env.SHOTS}/${name}-${language}.png`, fullPage: true });
  }
}

test("the approver sees what starts and can choose manual approval", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const sent: { path: string; body: Record<string, unknown> }[] = [];
  let policy = "manual";
  const pending = { ...base, requested_by: "approved-human", requested_via: "operator", starts_release_id: "1.5.0" };
  const installation = () => ({
    installation_id: "nginx-dev", enrollment: "enrolled",
    settings: { channel: "stable", version_range: "*", region: "korea-central", allowed_regions: [], windows: [], upgrade_policy: policy },
    configuration_digest: "b".repeat(64), reported_at: base.reported_at, schema_revision: 15,
    current_release: "1.4.0", health: "healthy", entities: entities.map((entity) => ({ ...entity, managed: true })), suppressions: [], open_plan: null, reports: [],
    last_evaluation: {
      outcome: "waiting", target_release_id: null, plan_id: null, evaluated_at: base.reported_at,
      checks: [{ release_id: "1.5.0", blocks: [{ reason_code: "operator_approval_required", details: [] }] }],
    },
  });
  await page.route("https://hub.test/**", async route => {
    const path = new URL(route.request().url()).pathname;
    if (path === "/auth/config") return route.fulfill({ json: { profile: "local-development" } });
    if (route.request().method() !== "GET") {
      const body = route.request().postDataJSON();
      sent.push({ path, body });
      if (path.endsWith("/execution-settings")) policy = body.upgrade_policy;
      return route.fulfill({ json: {} });
    }
    if (path === "/v1/enrollments/pending/nginx-dev") return route.fulfill({ json: pending });
    if (path === "/v1/installations/nginx-dev/execution-settings") {
      return route.fulfill({ json: { settings_digest: "d1", windows: [], plan_duration_minutes: 60 } });
    }
    if (path === "/v1/installations/nginx-dev") return route.fulfill({ json: installation() });
    if (path.startsWith("/v1/")) return route.fulfill({ status: 404, json: { error: "not_found" } });
    const file = path.startsWith("/assets/") ? path : "/index.html";
    return route.fulfill({
      body: await readFile(resolve("dist", `.${file}`)),
      contentType: file.endsWith(".js") ? "text/javascript" : file.endsWith(".css") ? "text/css" : "text/html",
    });
  });

  await page.goto("https://hub.test/enrollments/nginx-dev");
  await expect(page.getByRole("radio", { name: /Automatic \(default\)/ })).toBeChecked();
  await expect(page.getByText("The update to 1.5.0 starts right after you accept.")).toBeVisible();
  await page.getByRole("radio", { name: /Manual approval/ }).check();
  await page.getByLabel("Approver").fill("operator@example.com");
  await page.getByLabel("Verified key id").fill(base.installation_key_id);
  await pictures(page, "enrollment");
  await page.getByRole("button", { name: "Accept enrollment" }).click();
  await expect.poll(() => sent.length).toBe(1);
  expect(sent[0].body.upgrade_policy).toBe("manual");

  await page.goto("https://hub.test/installations/nginx-dev");
  await expect(page.getByText("1.5.0 waits for your approval. The update starts right after it.")).toBeVisible();
  const badge = page.locator(".lc-title-chips .badge").last();
  await expect(badge).toHaveText(/Awaiting approval/);
  await expect(badge).toHaveClass(/info/);
  await expect(page.getByText("Blocked")).toHaveCount(0);
  // The button comes before everything else on the page.
  expect((await page.getByRole("button", { name: "Approve the update to 1.5.0" }).boundingBox())!.y).toBeLessThan(500);
  await pictures(page, "installation");
  await page.getByRole("button", { name: "Approve the update to 1.5.0" }).click();
  await expect.poll(() => sent.at(-1)).toEqual({
    path: "/v1/installations/nginx-dev/approve-upgrade",
    body: { target_release_id: "1.5.0", confirmation: "1.5.0" },
  });
  await page.getByRole("button", { name: "Switch to automatic" }).click();
  await expect(page.getByRole("button", { name: "Switch to manual approval" })).toBeVisible();
  expect(sent.at(-1)?.body).toEqual({
    expected_settings_digest: "d1", confirmation: "nginx-dev", upgrade_policy: "auto",
  });
  for (const width of [993, 390]) {
    await page.setViewportSize({ width, height: 844 });
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  }
});
