// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The browser reaches every card of a diagram: find in page, scrolling to a card (what a screen reader does),
// and the keyboard. The answers are invented, so nothing leaves the test.
//
// Run: node console_rs/tests/canvas_reach_browser.check.cjs
const assert = require("node:assert/strict");
const { startServer, loadPlaywright } = require("./detail_panel_browser.check.cjs");
const { invented, SECOND_ROUND, STREAM } = require("./lite_drawers_browser.check.cjs");

const SCREENS = {
  "/governance/architecture": { card: ".ag-c[data-key], .ag-s[data-key]", open: ".ag-s.service" },
  "/governance/ontology": { card: ".ox-node[data-key]" },
};
const CARDS = (sel) => [...document.querySelectorAll(`.fp-canvas-layer:not(.is-old) :is(${sel})`)].filter((n) => n.offsetWidth);
const PLACE = `(sel, i) => { const n = (${CARDS})(sel)[i], b = n.closest(".fp-canvas").getBoundingClientRect(), r = n.getBoundingClientRect();
  const x = r.left + r.width / 2, y = r.top + r.height / 2; return { x: x - b.left, y: y - b.top, seen: x > b.left && x < b.right && y > b.top && y < b.bottom }; }`;

const FOCUS = `(n) => (n.matches("button, a, [tabindex]") ? n : n.querySelector("button, a, [tabindex]")).focus({ focusVisible: true })`;

// What the keyboard reaches lies under no button of the canvas and under no notice of the page.
const COVERED = ["/governance/architecture", "/governance/ontology", "/governance/ontology?tab=lineage"];
async function uncovered(page, address) {
  await page.goto(address, { waitUntil: "load" });
  const all = `[...document.querySelectorAll(".fp-canvas-layer:not(.is-old) :is(button, a, [tabindex])")].filter((n) => n.offsetWidth)`;
  await page.waitForFunction(`${all}.length > 1`); await page.waitForTimeout(700);
  const count = await page.evaluate(`${all}.length`);
  for (let i = 0; i < count; i += 1) {
    await page.evaluate(`${all}[${i}].focus({ focusVisible: true })`); await page.waitForTimeout(700);
    const cover = await page.evaluate(() => { const e = document.activeElement, r = e.getBoundingClientRect(), h = document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2); return e.contains(h) ? "" : h ? `${h.tagName}.${h.className}` : "outside the window"; });
    assert.equal(cover, "", `"${await page.evaluate(() => document.activeElement.innerText.slice(0, 40))}" is covered after the keyboard reached it`);
  }
  return count;
}

async function check(page, origin, screen, { card, open }) {
  const place = (i) => page.evaluate(`(${PLACE})(${JSON.stringify(card)}, ${i})`);
  const at = (i, how) => page.evaluate(`(${how})((${CARDS})(${JSON.stringify(card)})[${i}])`);
  await page.goto(origin + screen, { waitUntil: "load" });
  await page.waitForFunction(`(${CARDS})(${JSON.stringify(card)}).length > 1`);
  if (open) { await page.locator(open).first().click(); await page.waitForTimeout(700); }
  const canvas = page.locator(".fp-canvas"), count = await page.evaluate(`(${CARDS})(${JSON.stringify(card)}).length`);
  assert.ok(await canvas.getAttribute("aria-label"), "the canvas has a name");
  const nameless = await page.evaluate(`(${CARDS})(${JSON.stringify(card)}).filter((n) => !(n.getAttribute("aria-label") || n.innerText).trim()).length`);
  assert.equal(nameless, 0, "every card has a name");
  assert.equal(await canvas.evaluate((n) => { n.scrollTop = 20; const by = n.scrollTop; n.scrollTop = 0; return by; }), 0, "only the view scrolls, never the box around it");
  const buttons = () => page.evaluate(() => { const [a, b] = [".fp-canvas-zoom", ".fp-canvas"].map((q) => document.querySelector(q).getBoundingClientRect()); return [a.left - b.left, a.top - b.top].map(Math.round); });
  const fixed = await buttons();
  // Neither the picture nor the scroll of the browser has moved for 400 ms. A slow computer needs longer to get there.
  const rested = () => page.evaluate(async () => { const where = () => { const r = document.querySelector(".fp-canvas-layer:not(.is-old) .fp-canvas-world").getBoundingClientRect(); return `${r.x},${r.y},${r.width}`; };
    let last = where(), since = performance.now(); const end = since + 8000; while (performance.now() < end && performance.now() - since < 400) { await new Promise((d) => setTimeout(d, 50)); const now = where(); if (now !== last) { last = now; since = performance.now(); } } });
  const away = async (key) => { await canvas.focus(); for (let i = 0; i < 25; i += 1) await page.keyboard.press(key); await rested(); };

  await canvas.focus(); for (let i = 0; i < 5; i += 1) await page.keyboard.press("+");

  let hidden = 0;
  for (const key of ["ArrowRight", "ArrowLeft", "ArrowDown", "ArrowUp"]) {
    for (const i of new Set([0, count >> 1, count - 1])) {
      for (const behavior of ["instant", "smooth"]) {
        await away(key);
        hidden += !(await place(i)).seen;
        await at(i, `(n) => n.scrollIntoView({ block: "center", inline: "center", behavior: "${behavior}" })`);
        await (behavior === "smooth" ? rested() : page.waitForTimeout(60));
        const first = await place(i); await page.waitForTimeout(350); const later = await place(i);
        assert.ok(first.seen && later.seen, `${behavior} scroll to card ${i} after ${key}`);
        assert.ok(Math.hypot(first.x - later.x, first.y - later.y) < 2, "the picture stays where the browser put it");
      }
    }
    // Find in page. A link to a text (#:~:text=) uses the same search of the browser and the same scrolling.
    await away(key);
    const word = await at(count - 1, `(n) => { const w = document.createTreeWalker(n, 4); let t; while ((t = w.nextNode())) if (t.data.trim().length > 3) return t.data.trim(); }`);
    await page.goto(`${page.url().split("#")[0]}#:~:text=${encodeURIComponent(word).replace(/-/g, "%2D")}`);
    await page.waitForTimeout(700);
    const shown = await page.evaluate(`(${CARDS})(${JSON.stringify(card)}).some((n) => { if (!n.textContent.includes(${JSON.stringify(word)})) return false; const b = n.closest(".fp-canvas").getBoundingClientRect(), r = n.getBoundingClientRect(); return r.right > b.left && r.left < b.right && r.bottom > b.top && r.top < b.bottom; })`);
    assert.ok(shown, `the browser finds "${word}" after ${key}`);

    // The keyboard: the picture glides, and does not jump.
    await away(key);
    const from = await place(count - 1);
    const next = await at(count - 1, `async (n) => { (n.matches("button, a, [tabindex]") ? n : n.querySelector("button, a, [tabindex]")).focus({ focusVisible: true }); await new Promise(requestAnimationFrame); await new Promise(requestAnimationFrame); const r = n.getBoundingClientRect(), b = n.closest(".fp-canvas").getBoundingClientRect(); return { x: r.left + r.width / 2 - b.left, y: r.top + r.height / 2 - b.top }; }`);
    await page.waitForTimeout(900);
    const to = await place(count - 1), way = Math.hypot(to.x - from.x, to.y - from.y);
    assert.ok(to.seen, `the focused card is in sight after ${key}`);
    if (way > 200) assert.ok(Math.hypot(next.x - from.x, next.y - from.y) < way * 0.8, "the picture glides to the focus");
    await page.evaluate(() => document.activeElement.blur());
  }
  // A press while the picture glides and the browser has just scrolled it: the card stays under the pointer.
  await away("ArrowUp");
  const jump = await at(count - 1, `async (n) => { (${FOCUS})(n); await new Promise((r) => setTimeout(r, 50)); const view = n.closest(".fp-canvas-view"); view.scrollTop += 60;
    const a = n.getBoundingClientRect(), p = { bubbles: true, pointerId: 7, clientX: a.x + 5, clientY: a.y + 5 }; n.dispatchEvent(new PointerEvent("pointerdown", p));
    const b = n.getBoundingClientRect(); n.dispatchEvent(new PointerEvent("pointerup", p)); return Math.hypot(a.x - b.x, a.y - b.y); }`);
  assert.ok(jump < 2, `the picture jumps ${Math.round(jump)}px under a press`);
  assert.ok(hidden > 3, `the check has to start with cards out of sight (${hidden})`);
  assert.deepEqual(await buttons(), fixed, "the zoom buttons stay in their corner");

  // A view that was hidden comes back with the same picture.
  const before = await place(0);
  await canvas.evaluate(async (n) => { const p = n.parentElement; p.style.display = "none"; await new Promise((r) => setTimeout(r, 100)); p.style.display = ""; });
  await page.waitForTimeout(200);
  const after = await place(0);
  assert.ok(Math.hypot(before.x - after.x, before.y - after.y) < 2, "the picture survives being hidden");
  return hidden;
}

(async () => {
  const playwright = loadPlaywright();
  if (!playwright) { console.error("playwright is not installed; set NODE_PATH to a checkout that has it"); return 2; }
  const server = await startServer({ runtimeAssets: true }), origin = `http://127.0.0.1:${server.address().port}`;
  const answer = invented(SECOND_ROUND.answers), browser = await playwright.chromium.launch();
  let code = 0;
  const open = async (width) => {
    const context = await browser.newContext({ viewport: { width, height: 900 }, locale: "ko-KR", serviceWorkers: "block" }), page = await context.newPage(), errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    await context.route("**/*", async (route) => {
      const url = new URL(route.request().url());
      if (route.request().method() !== "GET") return route.abort();
      if (!url.pathname.startsWith("/api/")) return route.continue();
      if (STREAM.test(url.pathname)) return route.fulfill({ status: 200, contentType: "text/event-stream", body: ": ready\n\n" });
      const reply = await answer(route.request().url());
      return route.fulfill({ status: reply.status, contentType: reply.contentType, body: reply.body }).catch(() => {});
    });
    return { context, page, errors };
  };
  for (const [screen, parts] of Object.entries(SCREENS)) for (const width of [1440, 390]) {
    const { context, page, errors } = await open(width);
    try { const hidden = await check(page, origin, screen, parts); assert.deepEqual(errors, []); console.log(`ok - ${screen} at ${width}px: ${hidden} cards out of sight were reached`); }
    catch (e) { code = 1; console.log(`not ok - ${screen} at ${width}px: ${e.message.split("\n").slice(0, 4).join(" ")}`); }
    await context.close();
  }
  for (const screen of COVERED) {
    const { context, page } = await open(390);
    try { console.log(`ok - ${screen} at 390px: nothing covers the ${await uncovered(page, origin + screen)} places the keyboard reaches`); }
    catch (e) { code = 1; console.log(`not ok - ${screen} at 390px: ${e.message.split("\n").slice(0, 4).join(" ")}`); }
    await context.close();
  }
  await browser.close(); server.closeAllConnections(); server.close();
  return code;
})().then((code) => process.exit(code));
