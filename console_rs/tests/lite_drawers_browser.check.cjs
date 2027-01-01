// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check for the detail panels of the lite screens: opens every lite screen, clicks
// some items of every kind and compares the panel with the clicked row.
//
// Run: node console_rs/tests/lite_drawers_browser.check.cjs [options]
//   (no option)        templates of this checkout, invented answers (this is what CI runs)
//   --data URL         templates of this checkout, answers of a running console
//   --console URL      pages and answers of a running console
//   --screen a,b       only these screens, by path or by the last part of it
//   --lang ko|en       language of the screen (default ko)
//   --width N          width of the window (default 1440)
//   --per-kind N       items to click per kind of row (default 3)
//   --out DIR          write findings.json and a picture of each panel with a finding
//   --all-pictures     with --out: a picture of every panel
// Only GET leaves the browser; every other request is stopped, so a running console stays unchanged.
// What a running console answers is private: never commit files written by --out.
// Exit codes: 0 = no finding, 1 = findings, 2 = needs infrastructure.
const fs = require("node:fs");
const path = require("node:path");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");
const { clean, comparePanel, samePanels, writtenLines, azureNames } = require("./lite_drawers.rules.cjs");
const { FILE, FIXED_NOW } = require("./lite_drawers.record.cjs");
const { findItems, markItem, readPanels } = require("./lite_drawers.browser.cjs");

const CATALOG = path.join(__dirname, "../../config/console-menu-catalog.json");
const KNOWN = path.join(__dirname, "lite_drawers.known.json");
const PARALLEL = 7;
const MAX_ITEMS = 24;
const WITHOUT_ITEMS = new Set(["/settings/general", "/chat",
  // Every policy is changed in its own row.
  "/settings/runtime",
  // The component catalogue shows samples that open nothing on purpose.
  "/labs/components-overview", "/labs/components-drawer", "/labs/components-actions", "/labs/components-data", "/labs/components-chat", "/labs/components-visuals"]);
// Tabs with lists of their own. Each is opened and clicked like a screen.
const TABS = { "/settings/environment": ["&view=vulnerability-data"], "/governance/rules": ["ask", "rules", "watch", "std&view=mcsb", "vuln", "vuln&view=lens", "vuln&view=policy", "adv"], "/overview/cost-governance": ["efficiency", "cases"], "/evidence/reports": ["report&view=report"], "/governance/ontology": ["schema", "lineage", "lineage&stage=2", "instances&root=*"] };
const STREAM = /\/stream|\/pulse$/;

const MAIN_TEXT = () => (document.querySelector("main") || document.body).innerText;

// The screens of the second round: every screen of the menu that the lite edition does not have.
const SECOND_ROUND = {
  screens: () => liteScreens(undefined, [], (entry) => entry.edition_tier !== "lite"),
  known: path.join(__dirname, "round_two_drawers.known.json"),
  answers: path.join(__dirname, "round_two_drawers.fixtures.json"),
};

function liteScreens(node = JSON.parse(fs.readFileSync(CATALOG, "utf8")), found = [], wanted = (entry) => entry.edition_tier === "lite") {
  if (Array.isArray(node)) node.forEach((entry) => liteScreens(entry, found, wanted));
  else if (node && typeof node === "object") {
    if (node.path && node.edition_tier && wanted(node)) found.push(node.path);
    Object.values(node).forEach((entry) => liteScreens(entry, found, wanted));
  }
  return found;
}

function options(argv, round = { screens: liteScreens, known: KNOWN, answers: FILE }) {
  const read = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
  const only = read("--screen", "").split(",").filter(Boolean);
  return {
    data: read("--data", ""), console: read("--console", ""), lang: read("--lang", "ko"), out: read("--out", ""), allPictures: argv.includes("--all-pictures"),
    width: Number(read("--width", 1440)), perKind: Number(read("--per-kind", 3)),
    known: round.known, answers: round.answers,
    screens: round.screens().flatMap((p) => [p, ...(TABS[p] || []).map((tab) => `${p}?tab=${tab}`)]).filter((p) => !only.length || only.some((o) => o === p || o === p.split("?")[0] || p.split("?")[0].endsWith(`/${o}`))),
  };
}

// One answer per address for the whole run, so a row and its panel never come from different moments.
function answers(source) {
  const kept = new Map();
  return (address) => {
    const url = new URL(address);
    const key = url.pathname + url.search;
    if (!kept.has(key)) {
      kept.set(key, fetch(source + key, { signal: AbortSignal.timeout(30000) }).then(async (r) => ({
        status: r.status, contentType: r.headers.get("content-type") || "application/json", body: Buffer.from(await r.arrayBuffer()),
      })).catch((error) => ({ status: 504, contentType: "application/json", body: JSON.stringify({ error: String(error) }) })));
    }
    return kept.get(key);
  };
}

// The invented answers. An address that only differs in its query gets the answer of that path,
// in the asked language when there is one.
function invented(file = FILE) {
  const known = JSON.parse(fs.readFileSync(file, "utf8"));
  return async (address) => {
    const url = new URL(address);
    const same = Object.keys(known).filter((k) => k.split("?")[0] === url.pathname);
    const lang = `lang=${url.searchParams.get("lang")}`;
    const key = known[url.pathname + url.search] ? url.pathname + url.search : same.find((k) => k.split(/[?&]/).includes(lang)) || same[0];
    return { status: key ? 200 : 503, contentType: "application/json", body: JSON.stringify(key ? known[key] : { error: "harness" }), known: Boolean(key) };
  };
}

async function settled(page, read, { changedFrom, quiet = 400, limit = 4000 } = {}) {
  const end = Date.now() + limit;
  let last = null;
  let since = Date.now();
  while (Date.now() < end) {
    const now = await read().catch(() => null);
    const text = JSON.stringify(now);
    if (text !== last) [last, since] = [text, Date.now()];
    else if (Date.now() - since >= quiet && text !== changedFrom) return now;
    await page.waitForTimeout(100);
  }
  return last === null ? null : JSON.parse(last);
}

// Marks the row to click and reads it. A screen can draw its list twice while it loads, and a new list is Korean
// until it is translated, on a busy computer for more than a second. So a row that was replaced is looked up again,
// and a Korean row on an English screen gets time. One that stays Korean is still read as it is.
async function readRow(page, want, opts) {
  let mark = null;
  for (let i = 0; i < 40; i += 1) {
    let now = await page.evaluate(markItem, want).catch(() => null);
    if (!now) {
      await page.evaluate(findItems, opts.perKind);
      now = await page.evaluate(markItem, want).catch(() => null);
    }
    mark = now || mark;
    if (!mark || opts.lang !== "en" || !/[가-힣]/.test(mark.row)) break;
    await page.waitForTimeout(100);
  }
  return mark;
}

async function checkScreen(browser, screen, { origin, answer, opts }) {
  const opened = [];
  const written = new Set();
  const names = new Set();
  const started = Date.now();
  const result = { screen, clicked: 0, kinds: 0, findings: [], opened };
  const context = await (await browser()).newContext({ viewport: { width: opts.width, height: 900 }, locale: opts.lang === "en" ? "en-US" : "ko-KR", serviceWorkers: "block" });
  const page = await context.newPage();
  page.setDefaultTimeout(15000);
  const report = (rule, detail, item) => result.findings.push({ screen, kind: item?.kind || "", row: clean(item?.row).slice(0, 100), rule, detail });
  const once = new Set();
  const reportOnce = (rule, detail) => !once.has(rule + detail) && once.add(rule + detail) && report(rule, detail);
  if (opts.fixedTime) await page.clock.setFixedTime(FIXED_NOW);
  page.on("pageerror", (error) => reportOnce("page-error", clean(error.message).slice(0, 160)));
  page.on("dialog", (dialog) => (dialog.type() === "beforeunload" ? dialog.accept() : dialog.dismiss()).catch(() => {}));
  await context.route("**/*", async (route) => {
    const request = route.request();
    if (request.method() !== "GET") return route.abort();
    const url = new URL(request.url());
    if (!answer || !url.pathname.startsWith("/api/")) return route.continue();
    if (STREAM.test(url.pathname)) return route.fulfill({ status: 200, contentType: "text/event-stream", body: ": ready\n\n" });
    const reply = await answer(request.url());
    if (reply.status >= 400 && reply.known !== false) reportOnce("failed-request", `${reply.status} ${url.pathname}`);
    if (/json/.test(reply.contentType)) {
      try {
        const body = JSON.parse(String(reply.body));
        writtenLines(url.pathname, body).forEach((line) => written.add(line));
        azureNames(body).forEach((name) => names.add(name));
      } catch { /* not an answer to read */ }
    }
    return route.fulfill({ status: reply.status, contentType: reply.contentType, body: reply.body }).catch(() => {});
  });
  const load = async (address) => {
    // A click can still be on its way to another screen, which stops the first attempt.
    const go = () => page.goto(address, { waitUntil: "load" });
    await go().catch(() => page.waitForTimeout(700).then(go));
    await page.waitForLoadState("networkidle", { timeout: 4000 }).catch(() => {});
    await settled(page, () => page.evaluate(() => (document.querySelector("main") || document.body).innerText.length), { quiet: 700, limit: 6000 });
  };
  const home = origin + screen;
  try {
    await load(home);
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
    if (overflow > 1) report("sideways-scroll", `${overflow}px wider than the window`);
    let list = await page.evaluate(findItems, opts.perKind);
    for (let i = 0; i < 40 && !list.items.length && !WITHOUT_ITEMS.has(screen); i += 1) {
      await page.waitForTimeout(250);
      list = await page.evaluate(findItems, opts.perKind);
    }
    if (WITHOUT_ITEMS.has(screen)) list = { items: [], siblings: {} };
    if (!list.items.length && !WITHOUT_ITEMS.has(screen)) {
      // A running console may have nothing to list yet. Then the screen must say so.
      const saysSo = !opts.fixedTime && await page.evaluate(() => {
        const main = document.querySelector("main") || document.body;
        const seen = (what, says) => [...main.querySelectorAll(what)].some((e) => e.checkVisibility() && says.test(e.innerText.trim()));
        return seen("[class*=empty]", /.{8}/) || seen("h2,h3,h4", /없습니다\.?$|^No /);
      });
      if (!saysSo) report("no-items", "the screen shows nothing to click");
    }
    result.kinds = Object.keys(list.siblings).length;
    // A small laptop window: parts that may shrink lose their content there first.
    if (opts.width > 1280) {
      await page.setViewportSize({ width: 1280, height: 720 });
      await page.waitForTimeout(400);
    }
    const cut = (await page.evaluate(findItems, opts.perKind)).items.find((item) => item.shown < 0.5);
    await page.setViewportSize({ width: opts.width, height: 900 });
    await page.waitForTimeout(300);
    await page.evaluate(findItems, opts.perKind);
    if (cut) report("cut-off", `only ${Math.round(cut.shown * 100)}% of its height is visible in a small window`, cut);
    const linked = new Set();
    for (const want of list.items.slice(0, MAX_ITEMS)) {
      let mark = await readRow(page, want, opts);
      if (!mark) continue;
      let item = { ...want, row: mark.row };
      const before = await page.evaluate(readPanels, want);
      const beforeMain = await page.evaluate(MAIN_TEXT);
      const beforeUrl = page.url();
      const press = async () => {
        // A mouse that rests on the notice strip keeps its list open over the page.
        await page.mouse.move(0, 0);
        await page.locator("[data-drawer-check]").evaluate((e) => e.scrollIntoView({ block: "center" }), undefined, { timeout: 2500 });
        // A canvas does not scroll: it brings a card into view when the keyboard reaches it.
        await page.locator("[data-drawer-check]").evaluate((n) => n.closest(".fp-canvas") && n.focus({ focusVisible: true })).catch(() => {});
        // The picture glides there. On a busy computer it can start late, so the click waits until the card rests.
        await page.locator("[data-drawer-check]").evaluate(async (n) => {
          if (!n.closest(".fp-canvas")) return;
          for (let i = 0, still = 0, last = ""; i < 40 && still < 4; i += 1) {
            await new Promise((r) => setTimeout(r, 50)); await new Promise(requestAnimationFrame);
            const r = n.getBoundingClientRect(), now = `${r.x} ${r.y}`;
            still = now === last ? still + 1 : 0; last = now;
          }
        }).catch(() => {});
        await page.locator("[data-drawer-check]").click({ timeout: 2500 });
      };
      try {
        // Live data can redraw the item between finding and clicking it. A second try on a fresh page tells this from a real cover.
        await press().catch(async () => {
          await load(home);
          await page.evaluate(findItems, opts.perKind);
          // The fresh page has a new row, so the panel is compared with that one.
          mark = (await readRow(page, want, opts)) || mark;
          item = { ...want, row: mark.row };
          await press();
        });
      } catch (error) {
        const cover = error.message.split("\n").find((line) => line.includes("intercepts pointer events"))?.match(/<[^>]+>/);
        report("cannot-click", cover ? `covered by ${cover[0].slice(0, 120)}` : clean(error.message).slice(0, 120), item);
        if (opts.out) await page.screenshot({ path: path.join(opts.out, `${screen.slice(1).replace(/\//g, "_")}-covered.png`) });
        continue;
      }
      result.clicked += 1;
      const changedFrom = JSON.stringify(before);
      const after = (await settled(page, () => page.evaluate(readPanels, want), { changedFrom, limit: mark.open ? 1200 : 3500 })) || [];
      if (new URL(page.url()).pathname !== new URL(beforeUrl).pathname) {
        await load(home);
        await page.evaluate(findItems, opts.perKind);
        continue;
      }
      const changed = after.filter((a) => !before.some((b) => b.key === a.key && b.text === a.text));
      const panel = (changed.length ? changed : mark.open ? after : []).sort((a, b) => b.text.length - a.text.length)[0];
      if (!panel) {
        const same = page.url() === beforeUrl && (await page.evaluate(MAIN_TEXT)) === beforeMain;
        if (!mark.open && same) report("nothing-opens", "it looks clickable, but no panel opens", item);
        if (!same) {
          await load(home);
          await page.evaluate(findItems, opts.perKind);
        }
        continue;
      }
      // A summary card without a drawer chooses what the list shows. Undo that before the next click.
      if (!panel.overlay && /kpi/i.test(item.kind)) {
        await load(home);
        await page.evaluate(findItems, opts.perKind);
        continue;
      }
      const siblings = list.siblings[item.kind] || [];
      const found = comparePanel({ row: item.row, siblings, panel: panel.text, readable: panel.readable, facts: panel.facts, lang: opts.lang, written: [...written, ...panel.written], names });
      found.forEach(({ rule, detail }) => report(rule, detail, item));
      opened.push({ ...item, key: panel.key, panel: panel.text });
      if ((found.length || opts.allPictures) && opts.out) await page.screenshot({ path: path.join(opts.out, `${screen.slice(1).replace(/\//g, "_")}-${result.clicked}.png`) });

      // One item of each kind: Escape closes a panel over the page, and its address opens it again.
      const address = page.url();
      const first = !linked.has(item.kind);
      linked.add(item.kind);
      if (panel.overlay) {
        await page.keyboard.press("Escape");
        const closed = await page.waitForFunction((key) => ![...document.querySelectorAll("[role=dialog],dialog[open],aside,[class*=drawer]")].some((e) => (e.id || String(e.className).slice(0, 60)) === key && e.checkVisibility({ visibilityProperty: true, opacityProperty: true })), panel.key, { timeout: 1500 }).then(() => true, () => false);
        if (!closed && first) report("escape", "Escape does not close the panel", item);
        if (!closed) await load(home);
      }
      if (first && address !== beforeUrl && /[?&]item=/.test(address)) {
        await load(address);
        // A busy computer opens the panel later, so it is looked for a few times.
        let title = "";
        for (let i = 0; i < 12 && !title; i += 1) {
          if (i) await page.waitForTimeout(300);
          const again = (await page.evaluate(readPanels)).map((p) => clean(p.text)).join("\n");
          title = clean(panel.text.split("\n").map(clean).find((line) => line.length >= 6 && again.includes(line)));
        }
        if (!title) report("link", "the address of the open item does not open it again", item);
        await load(home);
      }
      await page.evaluate(findItems, opts.perKind);
    }
    samePanels(opened).forEach(({ item, rule, detail }) => report(rule, detail, item));
  } catch (error) {
    report("check-failed", clean(error.message).slice(0, 200));
  }
  await context.close().catch(() => {});
  result.seconds = Math.round((Date.now() - started) / 1000);
  return result;
}

async function run(opts) {
  if (!opts.screens.length) {
    console.error("no screen of this check has that name");
    return 1;
  }
  const playwright = loadPlaywright();
  if (!playwright) {
    console.error("playwright is not installed; set NODE_PATH to a checkout that has it");
    return 2;
  }
  if (opts.out) fs.mkdirSync(opts.out, { recursive: true });
  const live = opts.console || opts.data;
  opts.fixedTime = !live;
  const server = opts.console ? null : await startServer({ runtimeAssets: true });
  const origin = opts.console || `http://127.0.0.1:${server.address().port}`;
  const answer = live ? answers(live) : invented(opts.answers);
  // A browser that stops by itself is started again. Its screens fail in the first round and get their second try.
  let launched = playwright.chromium.launch();
  const browser = async () => {
    const mine = launched;
    if ((await mine).isConnected()) return mine;
    if (launched === mine) {
      console.log("the browser stopped by itself and was started again");
      launched = playwright.chromium.launch();
    }
    return launched;
  };
  const queue = [...opts.screens];
  const results = [];
  await Promise.all(Array.from({ length: PARALLEL }, async () => {
    while (queue.length) results.push(await checkScreen(browser, queue.shift(), { origin, answer, opts }));
  }));
  // The invented answers always give the same findings, so the ones that wait for the redesign of
  // their screen are listed. A listed one that is gone must leave the list, so it cannot come back.
  // The list is written for the Korean screens, so an English run may find fewer of them.
  const complete = opts.fixedTime && opts.lang === "ko" && opts.perKind === 3;
  const known = JSON.parse(fs.readFileSync(opts.known, "utf8"));
  const keyOf = (f) => [f.screen, f.rule, f.kind].filter(Boolean).join(" | ");
  // A click or a screen that was too slow on a busy computer gets one more try, with no other screen open.
  for (const [index, { screen, findings }] of results.entries()) {
    const listed = Object.keys(known).filter((k) => complete && k.startsWith(`${screen} | `));
    const seen = findings.map(keyOf);
    if (seen.some((k) => !known[k]) || listed.some((k) => !seen.includes(k))) results[index] = await checkScreen(browser, screen, { origin, answer, opts });
  }
  await (await launched).close();
  server?.closeAllConnections();
  server?.close();
  const waiting = new Set();
  for (const result of results) {
    result.findings = result.findings.filter((f) => !known[keyOf(f)] || !waiting.add(keyOf(f)));
    for (const key of Object.keys(known).filter((k) => complete && k.startsWith(`${result.screen} | `) && !waiting.has(k))) {
      result.findings.push({ screen: result.screen, kind: "", row: "", rule: "fixed", detail: `remove "${key}" from ${path.basename(opts.known)}` });
    }
  }
  if (waiting.size) console.log(`${waiting.size} known findings wait for the redesign of their screen`);
  results.sort((a, b) => opts.screens.indexOf(a.screen) - opts.screens.indexOf(b.screen));
  for (const { screen, clicked, kinds, seconds, findings } of results) {
    console.log(`${findings.length ? "not ok" : "ok"} - ${screen}: ${clicked} items of ${kinds} kinds clicked in ${seconds} s`);
    for (const f of findings) console.log(`    ${f.rule}${f.kind ? ` | ${f.kind}` : ""}${f.row ? ` | ${f.row}` : ""} | ${f.detail}`);
  }
  if (opts.out) fs.writeFileSync(path.join(opts.out, "findings.json"), JSON.stringify(results, null, 1));
  return results.some((r) => r.findings.length) ? 1 : 0;
}

module.exports = { liteScreens, answers, invented, options, run, SECOND_ROUND, STREAM };

if (require.main === module) run(options(process.argv.slice(2))).then((code) => process.exit(code));
