// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { expect, test, type Locator, type Page } from "@playwright/test";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";

// Interaction and media-state contracts for the operator UI: hover, pressed, and keyboard focus
// are three distinct states; forced-colors keeps filled actions and native select arrows; print
// drops the controls, never clips a table, and always uses the light palette.

function summary(id: string, over: Record<string, unknown> = {}) {
  return {
    installation_id: id, channel: "RELEASE", version_range: ">=1.4.0 <2.0.0",
    current_release: "1.5.0", target_release_id: "1.6.0", outcome: "waiting", health: "healthy",
    next_window_starts_at: "2026-12-26T02:00:00Z", next_window_ends_at: "2026-12-26T03:00:00Z",
    next_window_open: false, last_evaluated_at: "2026-10-25T01:12:00Z", ...over,
  };
}

function confirmation(planId: string) {
  return {
    installation_id: "prod-korea", plan_id: planId, exact_plan_digest: `sha256:${"c".repeat(64)}`,
    change_kind: "resource-replacement", title: `prod-korea - ${planId}`,
    summary: "Node size change recreates the runtime node pool", impact: "Three nodes are replaced in turn.",
    replace_count: 1, delete_count: 0, affected_addresses: ["module.example.node_pool.runtime"],
    foundation_ownership_verified: true, within_local_envelope: true, dry_run_succeeded: true,
    status: "pending", plan_current: true, created_at: "2026-10-26T00:00:00Z",
    decided_by: null, decided_at: null, decision_reason: null,
  };
}

async function stub(page: Page, theme: "light" | "dark") {
  await page.addInitScript(value => localStorage.setItem("fdai-hub-theme", value), theme);
  await page.route("https://hub.test/**", async route => {
    const path = new URL(route.request().url()).pathname;
    if (path === "/auth/config") {
      return route.fulfill({ json: {
        profile: "local-development",
        entra: { authenticated: false, actor: "local-operator", session: null, detected_accounts: [] },
      } });
    }
    if (path === "/v1/installations") {
      return route.fulfill({ json: { installations: [
        summary("prod-korea"),
        summary("prod-southeast-asia-secondary-operations-cluster-07", { outcome: "up-to-date" }),
        summary("staging-eu", { channel: "PREVIEW", outcome: "issued", health: "degraded" }),
        // The filter bar appears from six installations up.
        summary("dev-one"), summary("dev-two"), summary("dev-three"),
      ] } });
    }
    if (path === "/v1/confirmations") {
      return route.fulfill({ json: { confirmations: [confirmation("plan-0043"), confirmation("plan-0040")] } });
    }
    if (path === "/v1/bundle-imports") {
      return route.fulfill({ json: {
        last_bundle_id: null, last_imported_at: null, metadata_expiry_days: 30, imports: [],
      } });
    }
    if (path.startsWith("/v1/") || path.startsWith("/auth/")) {
      return route.fulfill({ status: 404, json: { error: "not stubbed" } });
    }
    const file = path.startsWith("/assets/") ? path.slice(1) : "index.html";
    return route.fulfill({
      body: await readFile(resolve("dist", file)),
      contentType: file.endsWith(".js") ? "text/javascript" : file.endsWith(".css") ? "text/css" : "text/html",
    });
  });
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("https://hub.test/installations");
  await expect(page.locator(".table-scroll tbody tr")).toHaveCount(6);
  // Colors are compared at rest, so the 0.14s state transitions must not blur a reading.
  await page.addStyleTag({ content: "*, *::before, *::after { transition: none !important; }" });
}

const paint = (target: Locator) => target.evaluate(element => {
  const style = getComputedStyle(element);
  return `${style.backgroundColor} ${style.borderTopColor} ${style.color}`;
});

/** Resolves a CSS color keyword, such as a system color, to its computed value. */
const resolved = (page: Page, color: string) => page.evaluate(value => {
  const probe = document.body.appendChild(document.createElement("span"));
  probe.style.color = value;
  const result = getComputedStyle(probe).color;
  probe.remove();
  return result;
}, color);

/** The populated list offers only secondary actions, so a sample button carries the filled style. */
async function filledSample(page: Page): Promise<Locator> {
  await page.locator(".m-head").evaluate(head => {
    const sample = document.createElement("button");
    sample.type = "button";
    sample.className = "btn primary";
    sample.textContent = "Sample action";
    head.append(sample);
  });
  return page.locator(".m-head .btn.primary");
}

for (const theme of ["light", "dark"] as const) {
  test(`${theme}: hover, pressed, and keyboard focus are distinct states`, async ({ page }) => {
    await stub(page, theme);
    const controls = {
      primary: await filledSample(page),
      secondary: page.locator(".m-head .btn:not(.primary)").first(),
    };
    for (const [name, control] of Object.entries(controls)) {
      await page.mouse.move(700, 880);
      await expect(control).toBeVisible();
      const rest = await paint(control);
      await control.hover();
      await expect.poll(() => paint(control), { message: `${name} hover` }).not.toBe(rest);
      const hover = await paint(control);
      await page.mouse.down();
      await expect.poll(() => paint(control), { message: `${name} pressed` }).not.toBe(hover);
      expect(await paint(control), `${name} pressed differs from rest`).not.toBe(rest);
      // Release away from the control so the press never activates it.
      await page.mouse.move(700, 880);
      await page.mouse.up();
      await expect.poll(() => paint(control), { message: `${name} returns to rest` }).toBe(rest);
    }

    const focus = await resolved(page, "var(--lc-focus)");
    const stops: string[] = [];
    for (let index = 0; index < 14; index += 1) {
      await page.keyboard.press("Tab");
      stops.push(await page.evaluate(() => {
        const element = document.activeElement!;
        const style = getComputedStyle(element);
        const label = (element.getAttribute("aria-label") ?? element.textContent ?? "").trim().slice(0, 40);
        const name = `${element.tagName.toLowerCase()}.${String(element.className).replace(/\s+/g, ".")} "${label}"`;
        return `${name} ${style.outlineStyle} ${style.outlineWidth} ${style.outlineColor}`;
      }));
    }
    expect(new Set(stops).size, "keyboard focus moves through distinct controls").toBeGreaterThan(8);
    // Every keyboard stop shows the same solid ring; no control falls back to a faint or absent one.
    // `body` is the wrap-around point after the last control, not a control.
    const controlsOnly = stops.filter(stop => !stop.startsWith("body."));
    expect(controlsOnly.filter(stop => !stop.endsWith(` solid 2px ${focus}`))).toEqual([]);
  });
}

test("forced colors keep filled actions, native select arrows, and the focus outline", async ({ page }) => {
  await stub(page, "dark");
  await page.emulateMedia({ forcedColors: "active" });
  const highlight = await resolved(page, "Highlight");
  const primary = await filledSample(page);
  const secondary = page.locator(".m-head .btn:not(.primary)").first();
  const background = (target: Locator) => target.evaluate(element => getComputedStyle(element).backgroundColor);
  expect(await background(primary)).toBe(highlight);
  expect(await background(secondary)).not.toBe(highlight);
  expect(await primary.evaluate(element => getComputedStyle(element).color))
    .toBe(await resolved(page, "HighlightText"));

  const select = page.locator(".lc-filter-row select.input").first();
  expect(await select.evaluate(element => getComputedStyle(element).backgroundImage)).toBe("none");
  expect(await select.evaluate(element => getComputedStyle(element).appearance)).toBe("auto");

  await select.focus();
  await page.keyboard.press("Shift+Tab");
  await page.keyboard.press("Tab");
  await expect(select).toBeFocused();
  expect(await select.evaluate(element => getComputedStyle(element).outlineColor)).toBe(highlight);
});

test("print drops the controls, wraps the table, and uses the light palette", async ({ page }) => {
  await stub(page, "dark");
  expect(await page.evaluate(() => getComputedStyle(document.body).backgroundColor)).not.toBe("rgb(255, 255, 255)");
  await page.setViewportSize({ width: 718, height: 1000 });
  await page.emulateMedia({ media: "print" });
  for (const selector of [".side", ".skip-link", ".m-head .btn", ".lc-filter-row"]) {
    await expect(page.locator(selector).first(), selector).toBeAttached();
    await expect(page.locator(selector).first(), selector).toBeHidden();
  }
  const printed = await page.evaluate(() => {
    const frame = document.querySelector(".table-scroll")!;
    const body = getComputedStyle(document.body);
    return {
      background: body.backgroundColor, text: body.color,
      overflow: getComputedStyle(frame).overflowX,
      clipped: frame.scrollWidth - frame.clientWidth,
      pageOverflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
    };
  });
  expect(printed).toEqual({
    background: "rgb(255, 255, 255)", text: "rgb(17, 24, 39)", overflow: "visible", clipped: 0,
    pageOverflow: 0,
  });
});

test("links, the review selection, and paired fields keep their state contract", async ({ page }) => {
  await stub(page, "light");
  const color = (target: Locator) => target.evaluate(element => getComputedStyle(element).color);

  // The item a decision is recorded for is marked; every other item is not.
  await page.goto("https://hub.test/confirmations");
  const selected = page.locator(".stack > .card.sel");
  await expect(selected).toHaveCount(1);
  await page.addStyleTag({ content: "*, *::before, *::after { transition: none !important; }" });
  const accent = await resolved(page, "var(--lc-accent)");
  expect(await selected.evaluate(element => getComputedStyle(element).boxShadow)).toContain(accent);
  expect(await page.locator(".stack > .card:not(.sel)").first()
    .evaluate(element => getComputedStyle(element).boxShadow)).toBe("none");
  await page.emulateMedia({ forcedColors: "active" });
  expect(await selected.evaluate(element => getComputedStyle(element).borderLeftWidth)).toBe("3px");
  await page.emulateMedia({ forcedColors: "none" });

  // A plain text link is pressed in a color that differs from both rest and hover.
  const link = selected.locator("a:not([class])").first();
  await page.mouse.move(700, 880);
  const rest = await color(link);
  await link.hover();
  const hover = await color(link);
  await page.mouse.down();
  const pressed = await color(link);
  await page.mouse.move(700, 880);
  await page.mouse.up();
  expect(new Set([rest, hover, pressed]).size, `${rest} / ${hover} / ${pressed}`).toBe(3);

  // Paired fields end on the same edge as single fields, and identifier inputs stay monospace.
  await page.goto("https://hub.test/bundle-import");
  const form = page.locator("form.catalog-panel");
  await expect(form).toBeVisible();
  const edges = await form.evaluate(element => {
    const right = (node: Element) => Math.round(node.getBoundingClientRect().right);
    return {
      single: right(element.querySelector(":scope > label > .input")!),
      pairs: [...element.querySelectorAll(":scope > .cols")].map(right),
    };
  });
  expect(edges.pairs.length).toBeGreaterThan(0);
  expect(edges.pairs.filter(edge => edge !== edges.single)).toEqual([]);
  expect(await form.locator(".input.mono").first()
    .evaluate(element => getComputedStyle(element).fontFamily)).toContain("Consolas");
});
