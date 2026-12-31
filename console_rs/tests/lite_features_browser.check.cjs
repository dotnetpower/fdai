// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check that no function of a lite screen disappears while the screen is redesigned.
//
// `lite_features.json` lists what each screen offered before the redesign: buttons, links, filters
// with their choices, tabs, columns, section titles, the actions of detail panels and the address
// parameters. A function that the browser no longer finds fails the check until its entry says
// where it went, for example "moved: export menu of the page head", "renamed: <new label>" or
// "removed: <who agreed and why>". An entry with "" must be on the screen.
//
// Run: node console_rs/tests/lite_features_browser.check.cjs [--screen a,b] [--add]
//   --add   also write functions that are new on the screen into the list
// Exit codes: 0 = every listed function is there or explained, 1 = some are missing, 2 = needs infrastructure.
const fs = require("node:fs");
const path = require("node:path");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");
const { findItems, markItem, readPanels } = require("./lite_drawers.browser.cjs");
const { liteScreens, invented } = require("./lite_drawers_browser.check.cjs");
const { FIXED_NOW } = require("./lite_drawers.record.cjs");

const LITE_FILE = path.join(__dirname, "lite_features.json");
const TEMPLATES = path.join(__dirname, "../templates");
const PARALLEL = 9;
const MAX_SWITCHES = 40;
// A tab whose items open panels of their own, besides the tab that is open at the start.
const ITEM_VIEWS = { "/evidence/reports": ["?view=report"], "/operations/alert-quality": ["?list=alerts"] };
// A screen that draws itself in several ways is walked once per way. A click on the choice of the way
// would hide the menus of the others, so `findSwitches` leaves the buttons with `data-res-mode` alone.
const WHOLE_VIEWS = { "/overview/resources": ["?mode=classic", "?mode=2d", "?mode=3d"] };
const EXPLAINED = /^(moved|renamed|removed): \S/;

function sources(dir) {
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const full = path.join(dir, entry.name);
    return entry.isDirectory() ? sources(full) : /\.(js|html)$/.test(entry.name) ? [fs.readFileSync(full, "utf8")] : [];
  });
}

// Runs in the page: every control and title of the page, or of the open panel.
function readFeatures(inPanel) {
  const visible = (e) => e.getClientRects().length > 0 && e.checkVisibility({ visibilityProperty: true, opacityProperty: true });
  const PANEL = "[role=dialog],dialog[open],aside,[class*=drawer],[class*=inspector],[id*=nspector],[id*=rawer]";
  const SHELL = "nav,[class*=breadcrumb],[class*=ticker],.sidebar,.topbar,[class*=topbar],[class*=side-nav],[class*=watermark]";
  const text = (e) => (e.getAttribute("aria-label") || e.innerText || e.getAttribute("title") || "").split("\n").map((s) => s.trim()).filter(Boolean)[0] || "";
  // A label can hold its own select. Its name is its own words, without the choices.
  const labelOf = (e) => {
    const label = e.labels?.[0]?.cloneNode(true);
    label?.querySelectorAll("select,input,textarea").forEach((n) => n.remove());
    return label?.textContent.trim();
  };
  const found = [];
  const add = (kind, label) => {
    const name = label.replace(/\s+/g, " ").replace(/\s*[(\[]?\d[\d,.]*\s*(건|개|회|%)?[)\]]?/g, "").replace(/[→›▸▾↕↓↑×✓]/g, "").trim();
    if (name.length >= 2 && name.length <= 60) found.push(`${inPanel ? "panel " : ""}${kind} | ${name}`);
  };
  for (const e of document.querySelectorAll("button,a[href],select,input,textarea,[role=tab],[role=menuitem],[role=menuitemradio],th,h1,h2,h3,h4,summary")) {
    if (!visible(e) || e.closest(SHELL) || Boolean(e.closest(PANEL)) !== inPanel) continue;
    const tag = e.tagName;
    if (tag === "SELECT") {
      const label = text(e).length && e.getAttribute("aria-label") ? e.getAttribute("aria-label") : labelOf(e) || e.id;
      add("filter", label);
      for (const option of e.options) add("choice", `${label}: ${option.text}`);
    } else if (/^(INPUT|TEXTAREA)$/.test(tag)) add("input", e.getAttribute("aria-label") || e.labels?.[0]?.innerText || e.placeholder || e.id);
    else if (tag === "TH") add("column", text(e));
    else if (/^H[1-4]$/.test(tag)) add("title", text(e));
    else add(tag === "A" ? "link" : e.getAttribute("role") === "tab" ? "tab" : "button", text(e));
  }
  return [...new Set(found)];
}

// Runs in the page: names what changes the view without leaving the screen (tabs, menus, folds), and
// marks the one called `wanted`. Names stay the same when a click draws the screen again.
function findSwitches(wanted) {
  const root = document.querySelector("main") || document.body;
  const names = [];
  document.querySelectorAll("[data-switch]").forEach((e) => e.removeAttribute("data-switch"));
  for (const e of root.querySelectorAll("[role=tab],[class*=seg-btn],[class*=tab-btn],button[aria-expanded=false],button[aria-haspopup],summary")) {
    if (!e.getClientRects().length || e.disabled || e.dataset.resMode || e.closest("nav,[role=dialog],aside,tbody,li,[class*=drawer],[class*=breadcrumb]")) continue;
    // Two tabs can each have an export menu with the same title and other entries.
    const tab = e.tagName === "SUMMARY" ? [...root.querySelectorAll("[role=tab][aria-selected=true]")].map((t) => t.innerText).join(" ") : "";
    const name = `${e.tagName} ${e.id} ${`${tab} ${e.getAttribute("aria-label") || e.innerText}`.replace(/[\d\s]+/g, " ").trim()}`;
    if (name === wanted && !names.includes(name)) e.setAttribute("data-switch", "");
    if (!names.includes(name)) names.push(name);
  }
  return names;
}

// `patience` makes every wait longer, for a computer that draws slowly. With `lost`, reading ends as soon as
// all of these functions were seen. When one stays away, the whole screen is read.
async function featuresOf(browser, screen, origin, answer, isStatic, patience = 1, lost = []) {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, locale: "ko-KR", timezoneId: "Asia/Seoul", serviceWorkers: "block" });
  await context.route("**/*", async (route) => {
    if (route.request().method() !== "GET") return route.abort();
    const url = new URL(route.request().url());
    if (url.origin !== origin) return route.abort();
    // "No content" keeps the page where it is when a click leads to another screen.
    if (route.request().isNavigationRequest() && url.pathname !== screen) return route.fulfill({ status: 204 });
    if (!url.pathname.startsWith("/api/")) return route.continue();
    if (/\/stream|\/pulse$/.test(url.pathname)) return route.fulfill({ contentType: "text/event-stream", body: ": ready\n\n" });
    const { status, contentType, body } = await answer(route.request().url());
    return route.fulfill({ status, contentType, body }).catch(() => {});
  });
  const page = await context.newPage();
  await page.clock.setFixedTime(FIXED_NOW);
  page.on("dialog", (dialog) => (dialog.type() === "beforeunload" ? dialog.accept() : dialog.dismiss()).catch(() => {}));
  const found = new Set();
  const collect = async (inPanel) => (await page.evaluate(readFeatures, inPanel)).forEach((f) => found.add(f));
  const complete = () => lost.length > 0 && lost.every((f) => found.has(f));
  const finish = async () => {
    await context.close();
    return [...found].filter(isStatic).sort();
  };
  let view = "";
  const load = async () => {
    // A click can still be reloading the screen, which stops the first attempt.
    const go = () => page.goto(origin + screen + view, { waitUntil: "load" });
    await go().catch(() => page.waitForTimeout(700).then(go));
    await page.waitForLoadState("networkidle", { timeout: 2000 * patience }).catch(() => {});
    await page.waitForTimeout(900 * patience);
  };
  for (view of WHOLE_VIEWS[screen] || [""]) {
    await load();
    await collect(false);
    if (complete()) return finish();
    // A tab can bring its own menus, so names found on the way join the queue, with the clicks that lead to them.
    // The menus and folds of a tab go before the next tab, because the next tab hides them.
    const isButton = (name) => name.startsWith("BUTTON");
    const atStart = await page.evaluate(findSwitches);
    const queue = [...atStart.filter((name) => !isButton(name)), ...atStart.filter(isButton)];
    const pathTo = new Map(queue.map((name) => [name, []]));
    const press = () => page.locator("[data-switch]").click({ timeout: 700 * patience }).then(() => true, () => false);
    for (let i = 0; i < Math.min(queue.length, MAX_SWITCHES); i += 1) {
      // A menu of the first tab is hidden after another tab was opened, so it is looked for on a fresh page.
      if (!(await page.evaluate(findSwitches, queue[i])).includes(queue[i])) {
        await load();
        for (const step of pathTo.get(queue[i])) {
          await page.evaluate(findSwitches, step);
          await press();
          await page.waitForTimeout(200 * patience);
        }
        await page.evaluate(findSwitches, queue[i]);
      }
      if (!(await press())) continue;
      await page.waitForTimeout(200 * patience);
      if (new URL(page.url()).pathname !== screen) {
        await load();
        continue;
      }
      await collect(false);
      if (complete()) return finish();
      for (const name of await page.evaluate(findSwitches)) {
        if (queue.includes(name)) continue;
        // Menus come first, so the rows of long lists do not use up MAX_SWITCHES before them.
        queue.splice(isButton(name) ? queue.length : i + 1, 0, name);
        pathTo.set(name, [...pathTo.get(queue[i]), queue[i]]);
      }
      await page.keyboard.press("Escape");
    }
  }
  for (view of [...(WHOLE_VIEWS[screen] || [""]), ...(ITEM_VIEWS[screen] || [])]) {
    await load();
    const { items } = await page.evaluate(findItems, 1);
    for (const item of items) {
      if (!(await page.evaluate(markItem, item))) {
        await page.evaluate(findItems, 1);
        if (!(await page.evaluate(markItem, item))) continue;
      }
      if (!(await page.locator("[data-drawer-check]").first().click({ timeout: 1500 * patience }).then(() => true, () => false))) continue;
      await page.waitForTimeout(700 * patience);
      if (new URL(page.url()).pathname === screen && (await page.evaluate(readPanels, item)).length) await collect(true);
      if (complete()) return finish();
      await load();
      await page.evaluate(findItems, 1);
    }
  }
  return finish();
}

// Address parameters come from the code: other screens, mails and chat answers link with them.
function parametersOf(screen) {
  const domain = screen.split("/")[1];
  const dir = path.join(TEMPLATES, domain);
  const text = [...(fs.existsSync(dir) ? sources(dir) : []), fs.existsSync(`${dir}.html`) ? fs.readFileSync(`${dir}.html`, "utf8") : ""].join("\n");
  return [...new Set([...text.matchAll(/(?:searchParams|params|sp|query|qs|url)\.(?:get|has)\(\s*["']([a-z_]+)["']/gi)].map((m) => `address | ?${m[1]}=`))].sort();
}

async function run(argv, { screens: all = liteScreens, file: FILE = LITE_FILE, answers } = {}) {
  const only = argv.includes("--screen") ? argv[argv.indexOf("--screen") + 1].split(",") : [];
  const screens = all().filter((p) => !only.length || only.some((o) => o === p || p.endsWith(`/${o}`)));
  if (!screens.length) {
    console.error("no screen of this check has that name");
    return 1;
  }
  const playwright = loadPlaywright();
  if (!playwright) {
    console.error("playwright is not installed; set NODE_PATH to a checkout that has it");
    return 2;
  }
  const words = sources(TEMPLATES).join("\n").replace(/\s+/g, " ");
  // A label that is not in the templates comes from data, so it is no function of the screen.
  const isStatic = (feature) => !/\bsample\b|스트림|본문으로 바로가기/.test(feature) && words.includes(feature.split(" | ")[1].split(": ").pop());
  const list = fs.existsSync(FILE) ? JSON.parse(fs.readFileSync(FILE, "utf8")) : {};
  const server = await startServer({ runtimeAssets: true });
  const origin = `http://127.0.0.1:${server.address().port}`;
  const browser = await playwright.chromium.launch();
  // The screens with the most controls first, so no long one is left for the end.
  const queue = [...screens].sort((a, b) => Object.keys(list[b] || {}).length - Object.keys(list[a] || {}).length);
  const now = {};
  const read = (screen, patience, lost) => {
    const once = () => featuresOf(browser, screen, origin, invented(answers), isStatic, patience, lost);
    // A screen that reloads itself in the middle of a step is read again from the start.
    return once().catch(once);
  };
  await Promise.all(Array.from({ length: PARALLEL }, async () => {
    while (queue.length) {
      const screen = queue.shift();
      now[screen] = await read(screen);
    }
  }));
  // What a busy computer drew too late is looked for once more, with no other screen open and longer waits, before it counts as missing.
  // The addresses come from the code below, so no screen can show them.
  for (const screen of screens) {
    const lost = Object.keys(list[screen] || {}).filter((f) => !list[screen][f] && !f.startsWith("address | ") && !now[screen].includes(f));
    if (lost.length) now[screen] = [...new Set([...now[screen], ...(await read(screen, 4, lost))])].sort();
  }
  for (const domain of new Set(screens.map((s) => s.split("/")[1]))) now[`/${domain}`] = [...(now[`/${domain}`] || []), ...parametersOf(`/${domain}`)];
  await browser.close();
  server.closeAllConnections();
  server.close();
  let failed = 0;
  for (const screen of Object.keys(now).sort()) {
    // An area such as /labs is also a screen. When that screen was not read, only its addresses are compared.
    const listed = Object.fromEntries(Object.entries(list[screen] || {}).filter(([f]) => screens.includes(screen) || f.startsWith("address | ")));
    const missing = Object.keys(listed).filter((f) => !now[screen].includes(f) && !EXPLAINED.test(listed[f]));
    const added = now[screen].filter((f) => !(f in listed));
    failed += missing.length;
    console.log(`${missing.length ? "not ok" : "ok"} - ${screen}: ${Object.keys(listed).length} listed, ${missing.length} missing, ${added.length} new`);
    missing.forEach((f) => console.log(`    missing: ${f}`));
    if (argv.includes("--add")) list[screen] = Object.fromEntries([...Object.keys(list[screen] || {}), ...added].sort().map((f) => [f, (list[screen] || {})[f] || ""]));
  }
  if (argv.includes("--add")) fs.writeFileSync(FILE, `${JSON.stringify(Object.fromEntries(Object.entries(list).sort(([a], [b]) => (a < b ? -1 : 1))), null, 1)}\n`);
  return failed ? 1 : 0;
}

module.exports = { run };

if (require.main === module) run(process.argv.slice(2)).then((code) => process.exit(code));
