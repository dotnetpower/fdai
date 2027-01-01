// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Every diagram tells how to change its size, in the same words, and does what the words say.
// The answers are invented. `FDAI_ZOOM_ORIGIN` names a running own console, to look at real data instead.
//
// Run: node console_rs/tests/zoom_hint_browser.check.cjs [--out DIR]
const assert = require("node:assert/strict");
const { startServer, loadPlaywright } = require("./detail_panel_browser.check.cjs");
const { invented, SECOND_ROUND, STREAM } = require("./lite_drawers_browser.check.cjs");

const CANVAS = { box: ".fp-canvas", size: ".fp-canvas-layer:not(.is-old) .fp-canvas-world", touch: true };
// The map of the resources is drawn by the graphics card. Its names are on a canvas that changes with the size.
const MAP = { box: ".ov-res-canvas", names: ".rmap-text", touch: true };
const SCREENS = [
  ["/governance/architecture", CANVAS], ["/governance/ontology", CANVAS], ["/governance/ontology?tab=concept", CANVAS], ["/governance/ontology?tab=lineage", CANVAS], ["/governance/ontology?tab=lineage&as=nodes", CANVAS],
  ["/agents/pantheon", { box: ".ag-org-svg-wrap", size: "#agOrgSvg" }],
  ["/agents/agents", { box: ".graph-canvas-stage:has(#agConstellationSvg)", size: "#agConstellationSvg" }],
  ["/governance/workflow-builder", { box: ".graph-canvas-stage:has(#wfDynamicSvg)", size: "#wfDynamicSvg" }],
  ["/overview/resources?mode=2d", MAP], ["/overview/resources?mode=3d", MAP],
  ["/labs/threat-map", { box: "[data-tm-stage]" }],
];
const WAYS = [["ko", "Ctrl + 스크롤로 확대/축소", {}], ["en", "⌘ + scroll to zoom", { mac: true }], ["ko", "두 손가락으로 확대/축소", { touch: true }]];

(async () => {
  const playwright = loadPlaywright();
  if (!playwright) { console.error("playwright is not installed; set NODE_PATH to a checkout that has it"); return 2; }
  const out = process.argv.includes("--out") ? process.argv[process.argv.indexOf("--out") + 1] : "";
  const only = process.env.FDAI_ZOOM_ONLY || "", own = process.env.FDAI_ZOOM_ORIGIN, server = own ? null : await startServer({ runtimeAssets: true }), origin = own || `http://127.0.0.1:${server.address().port}`;
  const second = invented(SECOND_ROUND.answers), first = invented(), browser = await playwright.chromium.launch();
  let code = 0;
  for (const [lang, words, { mac, touch }] of WAYS) for (const [screen, on] of SCREENS.filter(([at]) => at.includes(only))) {
    const context = await browser.newContext({ viewport: touch ? { width: 390, height: 844 } : { width: 1440, height: 900 }, hasTouch: !!touch, isMobile: !!touch, serviceWorkers: "block" }), page = await context.newPage(), errors = [];
    await context.addInitScript(([l, m]) => { localStorage.setItem("fdai-console-browser-prefs", JSON.stringify({ lang: l })); if (m) Object.defineProperty(navigator, "platform", { value: "MacIntel" }); }, [lang, mac]);
    page.on("pageerror", (e) => errors.push(e.message));
    if (!own) await context.route("**/*", async (route) => {
      const url = new URL(route.request().url());
      if (route.request().method() !== "GET") return route.abort();
      if (!url.pathname.startsWith("/api/")) return route.continue();
      if (STREAM.test(url.pathname)) return route.fulfill({ status: 200, contentType: "text/event-stream", body: ": ready\n\n" });
      const reply = await (on === MAP ? first : second)(route.request().url());
      return route.fulfill({ status: reply.status, contentType: reply.contentType, body: reply.body }).catch(() => {});
    });
    try {
      await page.goto(origin + screen, { waitUntil: "load" });
      const box = page.locator(on.box).first(), note = box.locator("xpath=ancestor-or-self::*[.//*[contains(@class,'fp-zoom-note')]][1]").locator(".fp-zoom-note").first(), flash = page.locator(".fp-zoom-flash");
      await box.waitFor(); await page.waitForTimeout(1500);
      if (touch && !on.touch) assert.equal(await note.isVisible(), false, "no hint for keys that a touch screen lacks");
      else {
        assert.equal((await note.innerText()).trim(), words);
        await box.scrollIntoViewIfNeeded();
        await note.evaluate((n) => n.scrollIntoView({ block: "center", behavior: "instant" })); await page.waitForTimeout(200);
        const hidden = await note.evaluate((n) => { n.style.pointerEvents = "auto"; const r = n.getBoundingClientRect(), y = r.top + r.height / 2, all = [r.left + 3, r.left + r.width / 2, r.right - 3].every((x) => n.contains(document.elementFromPoint(x, y))); n.style.pointerEvents = ""; return !all; });
        assert.equal(hidden, false, "nothing covers the hint");
      }
      if (!touch) {
        const r = await box.boundingBox(), size = () => (on.size ? page.locator(on.size).first().evaluate((n) => new DOMMatrix(getComputedStyle(n).transform).a) : null);
        await page.mouse.move(r.x + Math.min(r.width, 900) / 2, Math.max(r.y + 20, Math.min(r.y + r.height / 2, 780)));
        const before = await size(), names = () => page.locator(on.names).first().evaluate((n) => n.toDataURL()), drawn = on.names && await names();
        await page.mouse.wheel(0, 40); await page.waitForTimeout(250);
        assert.equal(await flash.count(), 1, "a scroll without the key tells how"); assert.equal(await flash.innerText(), words);
        if (out) await page.screenshot({ path: `${out}/zoom-${lang}-${screen.replace(/\W+/g, "-")}.png` });
        if (on.size) assert.ok(Math.abs(await size() - before) < 0.001, "a scroll without the key keeps the size");
        if (on.names) assert.ok(await names() === drawn, "a scroll without the key keeps the picture");
        await page.keyboard.down(mac ? "Meta" : "Control"); await page.mouse.wheel(0, -240); await page.waitForTimeout(400);
        if (on.size) assert.ok(await size() > before + 0.02, "the key and a scroll make it larger");
        if (on.names) assert.ok(await names() !== drawn, "the key and a scroll change the picture");
        assert.equal(await page.locator(".rmap-tip:not([hidden])").count(), 0, "the description of the resource that was under the pointer is gone");
        await page.keyboard.up(mac ? "Meta" : "Control");
        await page.mouse.wheel(0, 40); await page.waitForTimeout(150);
        assert.equal(await flash.count(), 0, "who knows it is not told again");
      } else if (out) await page.screenshot({ path: `${out}/zoom-touch-${screen.replace(/\W+/g, "-")}.png` });
      assert.deepEqual(errors, []); console.log(`ok - ${lang}${touch ? " touch" : mac ? " Mac" : ""}: ${screen}`);
    } catch (e) { code = 1; console.log(`not ok - ${lang}${touch ? " touch" : mac ? " Mac" : ""}: ${screen}: ${e.message.split("\n").slice(0, 5).join(" ").slice(0, 400)}`); }
    await context.close();
  }
  await browser.close(); server?.closeAllConnections(); server?.close();
  return code;
})().then((code) => process.exit(code));
