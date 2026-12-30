// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

import { expect, test, type Page } from "@playwright/test";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";

// Responsive and component-consistency contracts for populated screens: no horizontal overflow
// from desktop to phone, a compact phone shell with touch-sized targets, 44px controls from the
// compact-shell width (1024px) down, page actions beside the title, controls that share one
// height, and status chips that keep their content width.

const digest = "a".repeat(64);
const longId = "prod-southeast-asia-secondary-operations-cluster-07";

function summary(id: string, over: Record<string, unknown> = {}) {
  return {
    installation_id: id, channel: "RELEASE", version_range: ">=1.4.0 <2.0.0",
    current_release: "1.5.0", target_release_id: "1.6.0", outcome: "waiting", health: "healthy",
    next_window_starts_at: "2026-12-26T02:00:00Z", next_window_ends_at: "2026-12-26T03:00:00Z",
    next_window_open: false, last_evaluated_at: "2026-10-25T01:12:00Z", ...over,
  };
}

const detail = {
  installation_id: "prod-korea", enrollment: "enrolled", console_url: "https://console.example.com",
  settings: {
    channel: "RELEASE", version_range: ">=1.4.0 <2.0.0", region: "koreacentral",
    allowed_regions: ["koreacentral"],
    windows: [{ start: "02:00:00", duration_minutes: 60, timezone: "Asia/Seoul", allows_downtime: false }],
  },
  configuration_digest: digest, reported_at: "2026-10-25T01:00:00Z", schema_revision: 15,
  current_release: "1.5.0", health: "healthy",
  entities: [{
    entity_id: "core", kind: "workload", managed: true, ownership_gap: null, release_id: "1.5.0",
    health: "healthy",
  }],
  suppressions: [], open_plan: null, last_evaluation: null, reports: [],
};

const catalog = {
  releases: [{
    release_id: "1.5.0", digest, source_commit: "b".repeat(40), platform_tag: "linux-x86_64",
    channels: ["RELEASE"], schema_target: 15, schema_range: { minimum: 15, maximum: 15 },
    images: ["core-control-plane", "operator-service", "pgvector"].map((component, index) => ({
      section: "components", component, image_digest: `sha256:${String(index).repeat(64)}`,
    })),
    recall_notices: [],
  }],
};

const releaseHub = {
  endpoint: "http://127.0.0.1:8091", revision: 3, mode: "local-development", expired: false,
  releases: [{ id: "1.6.0", state: "published" }], release_count: 1,
  build_verification: "not-performed", trusted: false,
  release_details: {
    "1.6.0": {
      stencil_id: "standard", enabled_workloads: ["core-control-plane", "operator-service"],
      enabled_panel_count: 12, digest_verified: true,
    },
  },
};

async function stub(page: Page, theme: "light" | "dark" = "light") {
  await page.addInitScript(value => localStorage.setItem("fdai-hub-theme", value), theme);
  await page.route("https://hub.test/**", async route => {
    const request = route.request();
    const path = new URL(request.url()).pathname;
    if (!["GET", "HEAD"].includes(request.method())) throw new Error(`Unexpected mutation: ${path}`);
    if (path === "/auth/config") return route.fulfill({ json: { profile: "local-development" } });
    if (path === "/v1/installations/prod-korea") return route.fulfill({ json: detail });
    if (path === "/v1/installations") {
      return route.fulfill({ json: { installations: [
        summary("prod-korea"),
        summary(longId, { outcome: "up-to-date", target_release_id: null, next_window_open: true }),
        summary("staging-eu", { channel: "PREVIEW", outcome: "issued", health: "degraded" }),
        summary("dev-sandbox", { outcome: "no-eligible-release", health: "unhealthy", current_release: null }),
        // The filter bar appears from six installations up.
        summary("test-one"), summary("test-two"),
      ] } });
    }
    if (path === "/v1/release-hub/catalog") return route.fulfill({ json: releaseHub });
    if (path === "/v1/catalog/releases") return route.fulfill({ json: catalog });
    if (path.startsWith("/v1/")) return route.fulfill({ status: 404, json: { error: "not_found" } });
    const file = path.startsWith("/assets/") || path.startsWith("/brand/") ? path : "/index.html";
    return route.fulfill({
      body: await readFile(resolve("dist", `.${file}`)),
      contentType: file.endsWith(".js") ? "text/javascript"
        : file.endsWith(".css") ? "text/css"
        : file.endsWith(".svg") ? "image/svg+xml"
        : file.endsWith(".png") ? "image/png" : "text/html",
    });
  });
}

async function expectNoOverflow(page: Page, label: string) {
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), label).toBe(true);
  expect(await page.locator("main").evaluate(main => main.scrollWidth <= main.clientWidth), label).toBe(true);
}

function contrast(first: string, second: string): number {
  const luminance = (value: string) => {
    const channels = value.match(/[\d.]+/g)?.slice(0, 3).map(Number);
    if (!channels || channels.length !== 3) throw new Error(`Unsupported computed color: ${value}`);
    return channels.map(channel => {
      const component = channel / 255;
      return component <= 0.04045 ? component / 12.92 : ((component + 0.055) / 1.055) ** 2.4;
    }).reduce((total, channel, index) => total + channel * [0.2126, 0.7152, 0.0722][index]!, 0);
  };
  const values = [luminance(first), luminance(second)].sort((a, b) => b - a);
  return (values[0]! + 0.05) / (values[1]! + 0.05);
}

// The Installation ID field is drawn only after the list of bound installations is answered, later
// than the rest of the enrollment form.
const enrollmentIdField = (page: Page) => page.getByRole("textbox", { name: "Installation ID", exact: true });

const widths = [1440, 1100, 993, 760, 600, 390, 320];

for (const locale of ["en", "ko"] as const) {
  test(`populated screens stay inside every viewport width in ${locale}`, async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await stub(page);
    await page.goto("https://hub.test/");
    await expect(page.getByRole("link", { name: longId, exact: true })).toBeVisible();
    if (locale === "ko") {
      await page.getByRole("button", { name: "한국어", exact: true }).click();
      await expect(page.getByRole("heading", { name: "설치 현황", exact: true })).toBeVisible();
    }
    for (const width of widths) {
      await page.setViewportSize({ width, height: 844 });
      await expect(page.getByRole("link", { name: longId, exact: true })).toBeAttached();
      await expectNoOverflow(page, `installations at ${width}px`);
    }
    await page.getByRole("link", { name: "prod-korea", exact: true }).click();
    await expect(page.getByRole("heading", { name: "prod-korea", exact: true })).toBeVisible();
    for (const width of widths) {
      await page.setViewportSize({ width, height: 844 });
      await expectNoOverflow(page, `installation detail at ${width}px`);
    }
  });
}

async function readShell(page: Page) {
  return page.evaluate(() => {
    const box = (selector: string) => document.querySelector(selector)!.getBoundingClientRect();
    const shown = (element: HTMLElement) => {
      const rect = element.getBoundingClientRect();
      return rect.width > 0 && rect.height > 0;
    };
    const targets = (selector: string) => [...document.querySelectorAll<HTMLElement>(selector)].filter(shown)
      .map(element => ({ name: element.textContent?.trim() ?? "", height: element.getBoundingClientRect().height }));
    const side = document.querySelector<HTMLElement>(".side")!;
    const style = getComputedStyle(side);
    const doc = document.documentElement;
    return {
      position: style.position,
      backdrop: style.backdropFilter || style.getPropertyValue("-webkit-backdrop-filter"),
      top: box(".side").top, height: box(".side").height, width: box(".side").width,
      brand: box(".side .brand"), nav: box(".side a.it"), headingTop: box("main h1").top,
      mainWidth: box("main").width, viewport: doc.clientWidth, overflow: doc.scrollWidth - doc.clientWidth,
      barTargets: targets(".side a.it, .workspace-bar button"),
      barTop: box(".workspace-bar").top, barBottom: box(".workspace-bar").bottom, sideBottom: box(".side").bottom,
      navTops: [...document.querySelectorAll(".side a.it")].map(item => Math.round(item.getBoundingClientRect().top)),
    };
  });
}

test("the phone shell is a compact sticky bar with touch-sized targets in DOM order", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await stub(page);
  await page.goto("https://hub.test/");
  await expect(page.getByRole("heading", { name: "Installations", exact: true })).toBeVisible();

  // Brand, then the five destinations wrapped onto two rows, then one row of account, language, and
  // theme controls: the page title still starts in the top third of the screen.
  const shell = await readShell(page);
  expect(shell.position).toBe("sticky");
  expect(shell.backdrop).toContain("blur");
  expect(shell.height).toBeLessThanOrEqual(140);
  expect(shell.barBottom - shell.barTop).toBeLessThanOrEqual(72);
  expect(shell.headingTop).toBeLessThanOrEqual(250);
  expect(shell.nav.top).toBeGreaterThanOrEqual(shell.brand.bottom);
  expect(shell.navTops.length).toBe(5);
  expect(new Set(shell.navTops).size).toBe(2);
  expect(shell.barTargets.length).toBe(9);
  for (const target of shell.barTargets) expect(target.height, target.name).toBeGreaterThanOrEqual(44);
  expect(shell.overflow).toBeLessThanOrEqual(0);

  // Visual compaction does not reorder focus: skip link, navigation, then the workspace bar.
  const order: string[] = [];
  for (let index = 0; index < 10; index += 1) {
    await page.keyboard.press("Tab");
    order.push(await page.evaluate(() => {
      const element = document.activeElement as HTMLElement;
      return element.closest(".side-nav") ? "nav"
        : element.closest(".workspace-bar") ? "bar" : element.className;
    }));
  }
  expect(order).toEqual(["skip-link", ...Array(5).fill("nav"), ...Array(4).fill("bar")]);

  // The bar stays at the top of the viewport while the page scrolls under it. Without the list the
  // page is too short to scroll.
  await expect(page.getByRole("link", { name: longId, exact: true })).toBeVisible();
  await page.evaluate(() => window.scrollTo(0, 480));
  await expect.poll(() => page.evaluate(() => window.scrollY)).toBeGreaterThan(0);
  const scrolled = await readShell(page);
  expect(scrolled.top).toBe(0);
  // The workspace bar scrolls away with the page and never covers the pinned destinations.
  expect(scrolled.barTop).toBeLessThan(shell.barTop);
});

test("the tablet shell is one sticky bar and the desktop shell keeps the sidebar", async ({ page }) => {
  await page.setViewportSize({ width: 900, height: 800 });
  await stub(page);
  await page.goto("https://hub.test/");
  await expect(page.getByRole("heading", { name: "Installations", exact: true })).toBeVisible();

  const tablet = await readShell(page);
  expect(tablet.position).toBe("sticky");
  expect(tablet.height).toBeLessThanOrEqual(72);
  expect(tablet.barTop).toBeGreaterThanOrEqual(tablet.sideBottom);
  expect(tablet.headingTop).toBeLessThanOrEqual(160);
  expect(tablet.navTops.length).toBe(5);
  expect(new Set(tablet.navTops).size).toBe(1);
  // Brand and destinations share the row, and the content column uses the full width.
  expect(tablet.nav.left).toBeGreaterThanOrEqual(tablet.brand.right);
  expect(tablet.mainWidth).toBe(tablet.viewport);
  expect(tablet.overflow).toBeLessThanOrEqual(0);
  for (const target of tablet.barTargets) expect(target.height, target.name).toBeGreaterThanOrEqual(44);
  await expect(page.getByRole("group", { name: "Hub runtime boundary", exact: true })).toBeHidden();

  // Every destination is fully inside the row at each compact width, in both languages.
  for (const language of ["EN", "한국어"]) {
    await page.getByRole("button", { name: language, exact: true }).click();
    for (const width of [1024, 1001, 1000, 900, 768, 761]) {
      await page.setViewportSize({ width, height: 800 });
      const row = await page.locator(".side-nav").evaluate(nav => ({
        clipped: nav.scrollWidth - nav.clientWidth,
        rows: new Set([...nav.querySelectorAll("a.it")].map(item => Math.round(item.getBoundingClientRect().top))).size,
      }));
      expect(row, `${language} ${width}px`).toEqual({ clipped: 0, rows: 1 });
    }
  }

  // Above 1024px the sidebar returns with its runtime note, and the workspace bar is pinned beside it.
  await page.setViewportSize({ width: 1440, height: 900 });
  await expect(page.getByRole("group", { name: "허브 실행 경계", exact: true })).toBeVisible();
  const desktop = await readShell(page);
  expect(desktop.width).toBeGreaterThanOrEqual(200);
  expect(desktop.width).toBeLessThan(desktop.viewport / 3);
  expect(desktop.height).toBe(900);
  expect(desktop.navTops.length).toBe(5);
  expect(new Set(desktop.navTops).size).toBe(5);
  expect(desktop.overflow).toBeLessThanOrEqual(0);
});

test("phone form fields on /enrollments keep the 44px touch height, the file field included", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await stub(page);
  await page.goto("https://hub.test/enrollments");
  await expect(enrollmentIdField(page)).toBeVisible();
  // The file field is a button beside the file name; the native input behind it takes no space.
  const fields = await page.locator("main .input, main .lc-file-picker .btn").evaluateAll(nodes => nodes
    .filter(node => node.getBoundingClientRect().height > 0)
    .map(node => ({
      name: `${node.tagName.toLowerCase()}:${node.getAttribute("type") ?? ""}`,
      height: node.getBoundingClientRect().height,
    })));
  expect(fields.length).toBeGreaterThanOrEqual(2);
  for (const field of fields) expect(field.height, field.name).toBeGreaterThanOrEqual(44);
  await expectNoOverflow(page, "/enrollments 390");
});

// Every pressable control in the page body: buttons and button-styled links (row actions
// included), text fields and selects, section navigation links, tabs, and disclosures. Text links
// inside a sentence or a table cell follow their line and are not part of this contract.
const touchControls = ".btn, .input, .lc-subnav a, .tabs > button, summary";

async function readTouchControls(page: Page) {
  return page.locator("main").evaluate((main, selector) => [...main.querySelectorAll<HTMLElement>(selector)]
    .map(element => ({ element, rect: element.getBoundingClientRect() }))
    .filter(({ rect }) => rect.width > 0 && rect.height > 0)
    .map(({ element, rect }) => ({
      kind: element.matches(".lc-subnav a") ? "subnav"
        : element.matches(".btn") ? (element.closest("table") ? "row-button" : "button")
        : element.matches(".input") ? "field"
        : element.matches("summary") ? "disclosure" : "tab",
      name: `${element.tagName.toLowerCase()} "${(element.textContent ?? "").trim().slice(0, 32)}"`,
      // An unset minimum computes to `auto` or `0px`; both read as below the touch size.
      minHeight: Number.parseFloat(getComputedStyle(element).minHeight) || 0,
      height: rect.height,
    })), touchControls);
}

const touchScreens = [
  { path: "/", ready: (page: Page) => page.getByRole("link", { name: longId, exact: true }) },
  { path: "/installations/prod-korea", ready: (page: Page) => page.getByRole("heading", { name: "Installed modules", exact: true }) },
  // The stub has no update data, so this screen ends as an error card with its two buttons.
  { path: "/updates", ready: (page: Page) => page.getByRole("button", { name: "Try again", exact: true }) },
  { path: "/enrollments", ready: enrollmentIdField },
] as const;

// 1024px is the widest compact-shell viewport, 900x800 the reference tablet, 768px a portrait tablet.
for (const viewport of [{ width: 1024, height: 768 }, { width: 900, height: 800 }, { width: 768, height: 1024 }]) {
  test(`tablet controls keep the 44px touch height at ${viewport.width}x${viewport.height}`, async ({ page }) => {
    await page.setViewportSize(viewport);
    await stub(page);
    const seen: Record<string, number> = {};
    for (const screen of touchScreens) {
      await page.goto(`https://hub.test${screen.path}`);
      await expect(screen.ready(page)).toBeVisible();
      const controls = await readTouchControls(page);
      for (const control of controls) {
        const label = `${screen.path} ${control.kind} ${control.name}`;
        expect(control.minHeight, `computed min-height of ${label}`).toBeGreaterThanOrEqual(44);
        expect(control.height, `rendered height of ${label}`).toBeGreaterThanOrEqual(44);
        seen[control.kind] = (seen[control.kind] ?? 0) + 1;
      }
      await expectNoOverflow(page, `${screen.path} at ${viewport.width}px`);
    }
    // The screens above really exercise each kind: page and row buttons (the file field included),
    // fields, the three catalog and two deploy section links, the detail tabs, and a disclosure.
    expect(seen.button ?? 0, JSON.stringify(seen)).toBeGreaterThanOrEqual(5);
    expect(seen["row-button"] ?? 0, JSON.stringify(seen)).toBeGreaterThanOrEqual(1);
    expect(seen.field ?? 0, JSON.stringify(seen)).toBeGreaterThanOrEqual(5);
    expect(seen.subnav ?? 0, JSON.stringify(seen)).toBe(5);
    expect(seen.tab ?? 0, JSON.stringify(seen)).toBeGreaterThanOrEqual(2);
    expect(seen.disclosure ?? 0, JSON.stringify(seen)).toBeGreaterThanOrEqual(1);
  });
}

test("the touch height stops at the compact shell: 1025px keeps the dense desktop controls", async ({ page }) => {
  await page.setViewportSize({ width: 1025, height: 800 });
  await stub(page);
  await page.goto("https://hub.test/");
  await expect(page.getByRole("link", { name: longId, exact: true })).toBeVisible();
  const desktop = (await readTouchControls(page)).filter(control => control.kind === "button" || control.kind === "field");
  expect(desktop.length).toBeGreaterThanOrEqual(2);
  for (const control of desktop) expect(control.height, control.name).toBe(36);

  await page.goto("https://hub.test/updates");
  await expect(page.locator("main .lc-subnav a").first()).toBeVisible();
  const links = (await readTouchControls(page)).filter(control => control.kind === "subnav");
  expect(links.length).toBe(3);
  for (const link of links) expect(link.height, link.name).toBe(38);
});

test("page actions sit beside the title on desktop and below it on a phone", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await stub(page);
  await page.goto("https://hub.test/installations/prod-korea");
  const heading = page.getByRole("heading", { name: "prod-korea", exact: true });
  await expect(heading).toBeVisible();
  const read = () => page.evaluate(() => {
    const title = document.querySelector(".m-head h1")!.getBoundingClientRect();
    const actions = document.querySelector(".m-head .acts")!.getBoundingClientRect();
    const canvas = document.querySelector(".lc-page-canvas")!;
    const padding = Number.parseFloat(getComputedStyle(canvas).paddingRight);
    return { title, actions, contentRight: canvas.getBoundingClientRect().right - padding };
  });
  const desktop = await read();
  expect(desktop.actions.left).toBeGreaterThan(desktop.title.right);
  expect(desktop.actions.top).toBeLessThan(desktop.title.bottom);
  expect(Math.abs(desktop.actions.right - desktop.contentRight)).toBeLessThanOrEqual(1);

  await page.setViewportSize({ width: 390, height: 844 });
  const phone = await read();
  expect(phone.actions.top).toBeGreaterThanOrEqual(phone.title.bottom);
  expect(Math.abs(phone.actions.left - phone.title.left)).toBeLessThanOrEqual(1);
});

test("controls share one height and status chips keep their content width", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await stub(page);
  await page.goto("https://hub.test/");
  await expect(page.getByRole("link", { name: longId, exact: true })).toBeVisible();
  const heights = await page.locator(".lc-filter-row .input").evaluateAll(
    elements => elements.map(element => element.getBoundingClientRect().height),
  );
  expect(heights.length).toBe(4);
  expect(new Set(heights).size, JSON.stringify(heights)).toBe(1);
  // Label and control pairs of the filter row stay on one line at desktop and tablet widths.
  for (const width of [1440, 993]) {
    await page.setViewportSize({ width, height: 844 });
    const rows = await page.locator(".lc-filter-row .input").evaluateAll(
      elements => elements.map(element => Math.round(element.getBoundingClientRect().top)),
    );
    expect(new Set(rows).size, `${width}px: ${JSON.stringify(rows)}`).toBe(1);
  }

  await page.setViewportSize({ width: 1440, height: 900 });
  await page.getByRole("link", { name: "prod-korea", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Installed modules", exact: true })).toBeVisible();
  // The heading is drawn before the status chips are.
  await expect(page.locator(".module-grid .badge").nth(2)).toBeVisible();
  const chips = await page.locator(".module-grid .badge").evaluateAll(elements => elements.map(element => ({
    chip: element.getBoundingClientRect().width,
    cell: element.parentElement!.getBoundingClientRect().width,
  })));
  for (const chip of chips) expect(chip.chip).toBeLessThan(chip.cell / 2);
});

for (const theme of ["light", "dark"] as const) {
  test(`filled buttons keep readable labels in the ${theme} theme`, async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await stub(page, theme);
    await page.goto("https://hub.test/");
    await expect(page.getByRole("heading", { name: "Installations", exact: true })).toBeVisible();
    const samples = await page.evaluate(() => {
      const main = document.querySelector("main")!;
      return ["btn primary", "btn danger"].map(className => {
        const element = document.createElement("button");
        element.className = className;
        element.textContent = "Sample action";
        main.append(element);
        const style = getComputedStyle(element);
        const result = { className, color: style.color, background: style.backgroundColor };
        element.remove();
        return result;
      });
    });
    for (const sample of samples) {
      expect(contrast(sample.color, sample.background), sample.className).toBeGreaterThanOrEqual(4.5);
    }
  });
}
