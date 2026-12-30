// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// No name of a line stands behind a card, a title or another name, on the service map and in every service.
// The answers are invented. `FDAI_SYSTEM_MAP_ORIGIN` names a running own console, to look at real data instead.
//
// Run: node console_rs/tests/map_names_browser.check.cjs
const assert = require("node:assert/strict");
const { startServer, loadPlaywright } = require("./detail_panel_browser.check.cjs");
const { invented, SECOND_ROUND, STREAM } = require("./lite_drawers_browser.check.cjs");

const SCREEN = "/governance/architecture";
const LOOK = () => {
  const layer = document.querySelector(".fp-canvas-layer:not(.is-old)") || document, all = (q) => [...layer.querySelectorAll(q)].map((n) => ({ n, r: n.getBoundingClientRect() })).filter((x) => x.r.width);
  const names = all(".ag-lines text"), solid = all(".ag-c[data-key], .ag-s[data-key], .ag-nsg, .ag-f > .h b, .ag-f > .h small"), bad = [];
  const meets = (a, b) => a.left < b.right - 1 && b.left < a.right - 1 && a.top < b.bottom - 1 && b.top < a.bottom - 1;
  names.forEach((t, i) => {
    for (const s of [...solid, ...names.slice(i + 1)]) if (meets(t.r, s.r)) bad.push(`"${t.n.textContent}" meets ${s.n.className?.baseVal ?? s.n.className} ${s.n.textContent.slice(0, 30)}`);
  });
  return { names: names.length, bad };
};

(async () => {
  const playwright = loadPlaywright();
  if (!playwright) { console.error("playwright is not installed; set NODE_PATH to a checkout that has it"); return 2; }
  const own = process.env.FDAI_SYSTEM_MAP_ORIGIN, server = own ? null : await startServer({ runtimeAssets: true }), origin = own || `http://127.0.0.1:${server.address().port}`;
  const answer = invented(SECOND_ROUND.answers), browser = await playwright.chromium.launch();
  let code = 0;
  for (const lang of ["ko", "en"]) for (const width of [1920, 1440, 1000, 390]) {
    const context = await browser.newContext({ viewport: { width, height: 900 }, serviceWorkers: "block" }), page = await context.newPage(), errors = [];
    await context.addInitScript((l) => localStorage.setItem("fdai-console-browser-prefs", JSON.stringify({ lang: l })), lang);
    page.on("pageerror", (e) => errors.push(e.message));
    if (!own) await context.route("**/*", async (route) => {
      const url = new URL(route.request().url());
      if (route.request().method() !== "GET") return route.abort();
      if (!url.pathname.startsWith("/api/")) return route.continue();
      if (STREAM.test(url.pathname)) return route.fulfill({ status: 200, contentType: "text/event-stream", body: ": ready\n\n" });
      const reply = await answer(route.request().url());
      return route.fulfill({ status: reply.status, contentType: reply.contentType, body: reply.body }).catch(() => {});
    });
    try {
      const open = async (query) => { await page.goto(origin + SCREEN + query, { waitUntil: "load" }); await page.waitForSelector(".ag-s[data-key], .ag-c[data-key]"); await page.waitForTimeout(700); return page.evaluate(LOOK); };
      const map = await open(""), keys = await page.evaluate(() => [...document.querySelectorAll(".ag-s[data-key]")].map((n) => n.dataset.key));
      const bad = map.bad.map((b) => `map: ${b}`); let inside = 0;
      for (const key of keys) { const one = await open(`?scope=${encodeURIComponent(key)}`); inside += one.names; bad.push(...one.bad.map((b) => `${key}: ${b}`)); }
      assert.deepEqual(errors, []); assert.deepEqual(bad, []);
      assert.ok(inside, "the diagrams have to show names of lines");
      console.log(`ok - ${lang} at ${width}px: ${map.names} names on the map, ${inside} in ${keys.length} services`);
    } catch (e) { code = 1; console.log(`not ok - ${lang} at ${width}px: ${e.message.slice(0, 900)}`); }
    await context.close();
  }
  await browser.close(); server?.closeAllConnections(); server?.close();
  return code;
})().then((code) => process.exit(code));
