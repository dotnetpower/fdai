// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The part of check_screen.cjs that needs eyes and themes: opens a screen and one detail panel in
// both languages, both themes, and desktop and phone width. It reports text that is hard to read
// against its background, content wider than the window or cut off at its edge, and script errors, and keeps a picture of
// each view for a person to look at.
//
// Run: node console_rs/tests/screen_look.cjs --screen a,b --out DIR [--data URL]
// Text inside a drawn graph (SVG) and on a picture or gradient is not measured: look at the pictures.
const fs = require("node:fs");
const path = require("node:path");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");
const { findItems, markItem } = require("./lite_drawers.browser.cjs");
const { answers, invented, options, SECOND_ROUND, STREAM } = require("./lite_drawers_browser.check.cjs");
const { FILE, FIXED_NOW } = require("./lite_drawers.record.cjs");

const VIEWS = ["ko", "en"].flatMap((lang) => ["light", "dark"].flatMap((theme) => [1440, 390].map((width) => ({ lang, theme, width }))));
const PARALLEL = 6;
const PANEL = "#fdaiDrawerBackdrop:not([hidden]) .drawer-panel, #fdaiFloatDrawer:not([hidden]), .is-float-open";

// Runs in the page: visible text whose contrast is below WCAG AA (4.5, or 3 for large text).
function hardToRead(rootSelector) {
  const root = document.querySelector(rootSelector);
  if (!root) return [];
  const canvas = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
  // A canvas turns every notation (rgb, oklch, color-mix) into the same four numbers.
  const rgba = (color) => {
    canvas.clearRect(0, 0, 1, 1);
    canvas.fillStyle = color;
    canvas.fillRect(0, 0, 1, 1);
    const [r, g, b, a] = canvas.getImageData(0, 0, 1, 1).data;
    return [r, g, b, a / 255];
  };
  const over = (top, under) => [0, 1, 2].map((i) => top[i] * top[3] + under[i] * (1 - top[3])).concat(1);
  const luminance = (c) => c.slice(0, 3).map((v) => v / 255).map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)).reduce((sum, v, i) => sum + v * [0.2126, 0.7152, 0.0722][i], 0);
  const background = (el) => {
    const layers = [];
    for (let e = el; e; e = e.parentElement) {
      const style = getComputedStyle(e);
      if (style.backgroundImage !== "none") return null;
      const color = rgba(style.backgroundColor);
      if (color[3]) layers.push(color);
      if (color[3] === 1) break;
    }
    return layers.reverse().reduce((under, top) => over(top, under), [255, 255, 255, 1]);
  };
  const found = new Map();
  for (const el of root.querySelectorAll("*")) {
    if (el.closest("svg, [disabled], [aria-disabled=true], [aria-hidden=true]")) continue;
    const text = [...el.childNodes].filter((n) => n.nodeType === 3).map((n) => n.data.trim()).join(" ").trim();
    if (!/[\p{L}\p{N}]/u.test(text) || !el.getClientRects().length || !el.checkVisibility({ visibilityProperty: true, opacityProperty: true })) continue;
    const under = background(el);
    if (!under) continue;
    const style = getComputedStyle(el);
    const [a, b] = [luminance(over(rgba(style.color), under)), luminance(under)].sort((x, y) => y - x);
    const contrast = (a + 0.05) / (b + 0.05);
    const size = parseFloat(style.fontSize);
    const least = size >= 24 || (size >= 18.66 && Number(style.fontWeight) >= 700) ? 3 : 4.5;
    const key = `${el.tagName.toLowerCase()}.${String(el.className).split(/\s+/).slice(0, 2).join(".")}`;
    if (contrast < least && !found.has(key)) found.set(key, `${key} "${text.slice(0, 40)}" has contrast ${contrast.toFixed(1)}, needs ${least}`);
  }
  return [...found.values()];
}

// Runs in the page: text that starts inside the window and ends outside it, with nothing to scroll to it.
function cutOff(rootSelector) {
  const root = document.querySelector(rootSelector);
  const found = new Map();
  for (const el of root?.querySelectorAll("*") || []) {
    if (el.closest("svg, [aria-hidden=true]") || ![...el.childNodes].some((n) => n.nodeType === 3 && n.data.trim())) continue;
    if (!el.getClientRects().length || !el.checkVisibility({ visibilityProperty: true, opacityProperty: true })) continue;
    const range = document.createRange();
    range.selectNodeContents(el);
    const box = range.getBoundingClientRect();
    if (box.left >= innerWidth || box.right <= innerWidth + 2) continue;
    let safe = false;
    for (let e = el; e && e !== document.body && !safe; e = e.parentElement) {
      const style = getComputedStyle(e);
      // It can be scrolled to, it is shortened on purpose with "...", or it is only there for a screen reader.
      safe = style.clipPath !== "none" || (/auto|scroll/.test(style.overflowX) && e.scrollWidth > e.clientWidth) || (style.textOverflow === "ellipsis" && e.getBoundingClientRect().right <= innerWidth + 2);
    }
    const key = `${el.tagName.toLowerCase()}.${String(el.className).split(/\s+/)[0]}`;
    if (!safe && !found.has(key)) found.set(key, `${key} "${el.textContent.trim().slice(0, 40)}" is cut off at the edge of the window`);
  }
  return [...found.values()];
}

async function look(browser, screen, view, { origin, answer, opts }) {
  const name = `${screen.replace(/^\//, "").replace(/\W+/g, "-")}-${view.lang}-${view.theme}-${view.width}`;
  const findings = [];
  const context = await browser.newContext({ viewport: { width: view.width, height: 900 }, locale: view.lang === "en" ? "en-US" : "ko-KR", colorScheme: view.theme, reducedMotion: "reduce", serviceWorkers: "block" });
  try {
    await context.addInitScript((theme) => localStorage.setItem("fdai-mockup-theme", theme), view.theme);
    const page = await context.newPage();
    page.setDefaultTimeout(15000);
    if (!opts.data) await page.clock.setFixedTime(FIXED_NOW);
    page.on("pageerror", (error) => findings.push(`script error: ${error.message.slice(0, 160)}`));
    await context.route("**/*", async (route) => {
      const request = route.request();
      if (request.method() !== "GET") return route.abort();
      const url = new URL(request.url());
      if (!url.pathname.startsWith("/api/")) return route.continue();
      if (STREAM.test(url.pathname)) return route.fulfill({ status: 200, contentType: "text/event-stream", body: ": ready\n\n" });
      const { status, contentType, body } = await answer(request.url());
      // The invented person has saved Korean, and the general settings switch the page to the saved language.
      const own = !opts.data && url.pathname === "/api/v1/settings/general" ? body.replace(/"locale":\s*"\w+"/g, `"locale":"${view.lang}"`) : body;
      return route.fulfill({ status, contentType, body: own }).catch(() => {});
    });
    await page.goto(origin + screen, { waitUntil: "load" });
    await page.waitForLoadState("networkidle", { timeout: 5000 }).catch(() => {});
    await page.waitForTimeout(900);
    const used = await page.evaluate(() => [document.documentElement.lang.slice(0, 2), document.documentElement.dataset.theme || "light"]);
    if (used.join() !== [view.lang, view.theme].join()) findings.push(`the page is shown as ${used.join(", ")}`);
    const measure = async (where, selector) => {
      const wide = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
      if (wide > 1) findings.push(`${where}: ${wide}px wider than the window`);
      for (const read of [hardToRead, cutOff]) findings.push(...(await page.evaluate(read, selector)).map((f) => `${where}: ${f}`));
    };
    await measure("screen", "main, body");
    await page.screenshot({ path: path.join(opts.out, `${name}.png`) });
    const { items } = await page.evaluate(findItems, 1);
    for (const item of items.slice(0, 3)) {
      if (!(await page.evaluate(markItem, item).catch(() => null))) continue;
      await page.locator("[data-drawer-check]").click({ timeout: 2500 }).catch(() => {});
      if (!(await page.locator(PANEL).first().waitFor({ timeout: 2500 }).then(() => true, () => false))) continue;
      await page.waitForTimeout(500);
      await measure("detail panel", PANEL);
      await page.screenshot({ path: path.join(opts.out, `${name}-panel.png`) });
      break;
    }
  } catch (error) {
    findings.push(`could not be read: ${String(error.message).split("\n")[0]}`);
  } finally {
    await context.close();
  }
  return { name, findings };
}

async function run(argv) {
  const lite = options(argv);
  const second = options(argv, SECOND_ROUND);
  const playwright = loadPlaywright();
  if (!playwright) {
    console.error("playwright is not installed; run npm ci in console/ of the primary checkout");
    return 2;
  }
  if (!lite.out || !(lite.screens.length + second.screens.length)) {
    console.error("give --out DIR and a --screen that is in the menu");
    return 2;
  }
  fs.mkdirSync(lite.out, { recursive: true });
  const server = await startServer({ runtimeAssets: true });
  const origin = `http://127.0.0.1:${server.address().port}`;
  const browser = await playwright.chromium.launch();
  const live = lite.data && answers(lite.data);
  const queue = [[lite.screens, FILE], [second.screens, SECOND_ROUND.answers]].flatMap(([screens, file]) => {
    const answer = live || invented(file);
    return screens.filter((s) => !s.includes("?")).flatMap((screen) => VIEWS.map((view) => [screen, view, answer]));
  });
  const results = [];
  await Promise.all(Array.from({ length: PARALLEL }, async () => {
    while (queue.length) {
      const [screen, view, answer] = queue.shift();
      results.push(await look(browser, screen, view, { origin, answer, opts: lite }));
    }
  }));
  await browser.close();
  server.closeAllConnections();
  server.close();
  for (const { name, findings } of results.sort((a, b) => a.name.localeCompare(b.name))) {
    console.log(`${findings.length ? "not ok" : "ok"} - ${name}`);
    findings.forEach((f) => console.log(`    ${f}`));
  }
  return results.some((r) => r.findings.length) ? 1 : 0;
}

if (require.main === module) run(process.argv.slice(2)).then((code) => process.exit(code));
