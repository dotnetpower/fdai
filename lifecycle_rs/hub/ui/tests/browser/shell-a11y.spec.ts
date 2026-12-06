import { expect, test, type Page } from "@playwright/test";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";

// Shell contracts shared by every operator screen: skip link, focus indicator, status colors in
// both themes, the not-found screen, the empty state, and no horizontal overflow on phones.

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

async function stub(page: Page, theme: "light" | "dark" = "light") {
  await page.addInitScript(value => localStorage.setItem("fdai-hub-theme", value), theme);
  await page.route("https://hub.test/**", async route => {
    const request = route.request();
    const path = new URL(request.url()).pathname;
    if (!["GET", "HEAD"].includes(request.method())) throw new Error(`Unexpected mutation: ${path}`);
    if (path === "/auth/config") return route.fulfill({ json: { profile: "local-development" } });
    if (path === "/v1/installations") return route.fulfill({ json: { installations: [] } });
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

async function expectNoOverflow(page: Page) {
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  expect(await page.locator("main").evaluate(main => main.scrollWidth <= main.clientWidth)).toBe(true);
}

test("the skip link is the first tab stop and moves focus to the main region", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await stub(page);
  await page.goto("https://hub.test/");
  await expect(page.getByRole("heading", { name: "Installations", exact: true })).toBeVisible();
  await expect(page).toHaveTitle("Installations - FDAI Lifecycle Hub");
  await page.keyboard.press("Tab");
  const skip = page.getByRole("link", { name: "Skip to main content", exact: true });
  await expect(skip).toBeFocused();
  await expect(skip).toBeInViewport();
  await page.keyboard.press("Enter");
  await expect(page.locator("main#hub-main")).toBeFocused();
  expect(new URL(page.url()).hash).toBe("");
  await expect(page.getByLabel("Lifecycle Hub").locator("a.it")).toHaveCount(3);
  await expect(page.getByLabel("Lifecycle Hub").getByRole("link", { name: "Installations", exact: true }))
    .toHaveAttribute("aria-current", "page");
});

for (const theme of ["light", "dark"] as const) {
  test(`focus outline and status colors stay legible in the ${theme} theme`, async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await stub(page, theme);
    await page.goto("https://hub.test/");
    await expect(page.getByRole("region", { name: "Prerequisite readiness", exact: true })).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.dataset.theme ?? "light")).toBe(theme);

    // Keyboard focus draws a solid 2px outline that contrasts with the surface behind it.
    await page.keyboard.press("Tab");
    await page.keyboard.press("Tab");
    const focused = await page.evaluate(() => {
      const element = document.activeElement as HTMLElement;
      const style = getComputedStyle(element);
      return {
        tag: element.tagName, style: style.outlineStyle, width: style.outlineWidth,
        color: style.outlineColor,
        surface: getComputedStyle(document.querySelector(".side")!).backgroundColor,
      };
    });
    expect(focused.tag).toBe("A");
    expect(focused.style).toBe("solid");
    expect(focused.width).toBe("2px");
    expect(contrast(focused.color, focused.surface)).toBeGreaterThanOrEqual(3);

    // Every status badge and banner pairs its text with its own tinted surface.
    const samples = await page.evaluate(() => {
      const main = document.querySelector("main")!;
      const read = (className: string, tag: string) => {
        const element = document.createElement(tag);
        element.className = className;
        element.textContent = "Sample status";
        main.append(element);
        const style = getComputedStyle(element);
        const result = { className, color: style.color, background: style.backgroundColor };
        element.remove();
        return result;
      };
      return [
        ...["ok", "warn", "fail", "info"].map(state => read(`badge ${state}`, "span")),
        ...["ok", "warn", "fail", "info"].map(state => read(`banner ${state}`, "p")),
      ];
    });
    for (const sample of samples) {
      expect(contrast(sample.color, sample.background), sample.className).toBeGreaterThanOrEqual(4.5);
    }
  });
}

test("an unknown path explains itself and offers the way back", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await stub(page);
  await page.goto("https://hub.test/no/such/screen");
  await expect(page.getByRole("heading", { name: "Page not found", exact: true })).toBeVisible();
  await expect(page).toHaveTitle("Page not found - FDAI Lifecycle Hub");
  await expect(page.locator(".not-found code")).toHaveText("/no/such/screen");
  for (const width of [390, 320]) {
    await page.setViewportSize({ width, height: 844 });
    await expectNoOverflow(page);
  }
  // At this width the language buttons sit in the settings panel of the compact bar.
  await page.locator(".side-controls-toggle").click();
  await page.getByRole("button", { name: "한국어", exact: true }).click();
  // The panel covers the page at this width; Escape closes it and returns to the content.
  await page.keyboard.press("Escape");
  await expect(page.locator("#hub-side-controls")).toBeHidden();
  await expect(page.getByRole("heading", { name: "화면을 찾을 수 없습니다", exact: true })).toBeVisible();
  await page.getByRole("link", { name: "설치 환경으로 이동", exact: true }).click();
  await expect(page.getByRole("heading", { name: "설치 환경", exact: true })).toBeVisible();
  expect(new URL(page.url()).pathname).toBe("/installations");
});

test("the empty installations list states the reason and stays inside a phone viewport", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await stub(page);
  await page.goto("https://hub.test/");
  // An empty fleet shows the guided onboarding launchpad: readiness strip, then two start paths.
  const readiness = page.getByRole("region", { name: "Prerequisite readiness", exact: true });
  await expect(readiness.locator(".lc-readiness-item")).toHaveCount(3);
  await expect(readiness.getByText("0 enrolled · 0 pending", { exact: true })).toBeVisible();
  const paths = page.getByRole("region", { name: "Get started paths", exact: true });
  await expect(paths.getByRole("heading", { level: 2 })).toHaveText([
    "Provision a new FDAI environment in Azure", "Enroll an existing FDAI installation",
  ]);
  await expect(paths.getByRole("link", { name: "Open Guided Azure Setup (/setup)", exact: true }))
    .toHaveAttribute("href", "/setup");
  await expect(paths.getByRole("link", { name: "Go to Enrollment & Approval", exact: true }))
    .toHaveAttribute("href", "/enrollments");
  await expectNoOverflow(page);
  for (const width of [993, 390, 320]) {
    await page.setViewportSize({ width, height: 844 });
    await expect(page.getByRole("heading", { name: "Installations", exact: true })).toBeVisible();
    await expectNoOverflow(page);
  }
});

test("the sidebar keeps three destinations with the pending badge, runtime identity, and language toggle", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await stub(page);
  await page.route("https://hub.test/v1/setup/status", route => route.fulfill({
    json: {
      ready: true, hub_key_id: "hubkey-0000000000000000", remote_mode: false,
      bootstrap_setup_available: true, enrolled_count: 0, pending_count: 2,
      catalog_configured: false, accepted_catalog_revision: null,
      accepted_catalog_expires_at: null, accepted_release_count: 0,
      release_hub_endpoint: "", storage_backend: "file",
    },
  }));
  await page.goto("https://hub.test/updates");
  const sidebar = page.getByRole("navigation", { name: "Lifecycle Hub", exact: true });
  await expect(sidebar.locator("a.it .it-label")).toHaveText([
    "Installations", "Updates & Catalog", "Enrollments",
  ]);
  await expect(sidebar.locator('a.it[aria-current="page"] .it-label')).toHaveText("Updates & Catalog");
  const badge = sidebar.locator(".side-count-badge");
  await expect(badge).toHaveText("2");
  await expect(badge).toHaveAttribute("aria-label", "2 pending");
  const identity = page.getByRole("group", { name: "Hub runtime identity", exact: true });
  await expect(identity).toContainText("Local Bootstrap Hub");
  await expect(identity).toContainText("hubkey-000000000 · file");

  // The section navigation belongs to Updates & Catalog and follows the open section.
  const sections = page.getByRole("navigation", { name: "Catalog and governance sections", exact: true });
  await expect(sections.getByRole("link")).toHaveText([
    "Signed Updates", "Release Hub & Trust Pin", "Accepted Releases", "Offline Bundles", "Audit Log",
  ]);
  await expect(sections.locator('a[aria-current="page"]')).toHaveText("Signed Updates");
  await sections.getByRole("link", { name: "Audit Log", exact: true }).click();
  expect(new URL(page.url()).pathname).toBe("/audit");
  await expect(sections.locator('a[aria-current="page"]')).toHaveText("Audit Log");
  await expect(sidebar.locator('a.it[aria-current="page"] .it-label')).toHaveText("Updates & Catalog");

  // The language toggle reports its state, relabels the sidebar, and persists the shared key.
  const language = page.getByRole("group", { name: "Language", exact: true });
  await expect(language.getByRole("button", { name: "EN", exact: true })).toHaveAttribute("aria-pressed", "true");
  await language.getByRole("button", { name: "한국어", exact: true }).click();
  await expect(page.getByRole("button", { name: "한국어", exact: true })).toHaveAttribute("aria-pressed", "true");
  await expect(sidebar.locator("a.it .it-label")).toHaveText(["설치 환경", "업데이트 · 카탈로그", "등록 요청"]);
  await expect(badge).toHaveAttribute("aria-label", "대기 2건");
  expect(await page.evaluate(() => [
    document.documentElement.lang, localStorage.getItem("fdai-lifecycle-hub-locale"),
  ])).toEqual(["ko", "ko"]);
  await expectNoOverflow(page);

  // Enrollments is its own destination and does not carry the catalog section navigation.
  await sidebar.locator("a.it").nth(2).click();
  expect(new URL(page.url()).pathname).toBe("/enrollments");
  await expect(sidebar.locator('a.it[aria-current="page"] .it-label')).toHaveText("등록 요청");
  await expect(page.locator(".lc-subnav")).toHaveCount(0);
  await page.setViewportSize({ width: 390, height: 844 });
  await expectNoOverflow(page);

  // A saved language is announced on the next load too, as when returning from /setup.
  await page.reload();
  await expect(sidebar.locator("a.it .it-label")).toHaveText(["설치 환경", "업데이트 · 카탈로그", "등록 요청"]);
  await expect(page.locator("html")).toHaveAttribute("lang", "ko");
});
