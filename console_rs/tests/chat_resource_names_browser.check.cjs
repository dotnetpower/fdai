// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check of `#` in the chat: the list of resources, the chip, and the ID in the request.
// All data here is invented.
//
// Run: node console_rs/tests/chat_resource_names_browser.check.cjs [folder for pictures]. Exit codes: 0 = passed, 1 = failed.
const assert = require("node:assert/strict");
const path = require("node:path");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");

const PICTURES = process.argv[2];
const one = (name, rg, kind = "virtual-machine") => ({ id: `scope-1/resource-group/${rg}/providers/example/${name}`, name, rg, icon: `/azure-icons/${kind}.svg`, resource_type: "compute.vm" });
const ALL = [one("vm-web-1", "rg-shop"), one("vm-web-1", "rg-test"), one("vm-web-1-disk", "rg-shop", "disks"), one("vm-batch-with-a-very-long-name-that-does-not-fit-0001", "rg-with-a-long-name-as-well-0001")];
const VIEWS = [["ko", "light", 1440, 900], ["en", "dark", 1440, 900], ["ko", "dark", 390, 844]];

async function check(browser, origin, [lang, theme, width, height]) {
  const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 2 });
  page.setDefaultTimeout(10000);
  const errors = [], sent = [], searched = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.addInitScript(([l, t]) => {
    localStorage.setItem("fdai-console-browser-prefs", JSON.stringify({ lang: l }));
    localStorage.setItem("fdai-mockup-theme", t);
  }, [lang, theme]);
  await page.route(/\/api\/v1\/console\/autocomplete\?/, async (route) => {
    const q = new URL(route.request().url()).searchParams.get("q");
    searched.push(q);
    // The answer to the first letter comes last.
    if (q === "v") await new Promise((done) => setTimeout(done, 400));
    await route.fulfill({ json: { items: ALL.filter((r) => r.name.includes(q)) } }).catch(() => {});
  });
  await page.route(/\/api\/v1\/chat\/(stream|messages)$/, (route) => {
    sent.push(route.request().postDataJSON());
    return route.fulfill({ contentType: "text/event-stream", body: 'event: done\ndata: {"answer":"ok","session_id":"s","turn_index":0}\n\n' });
  });
  await page.goto(`${origin}/chat`);
  // shell.rs adds the engine.
  if (!(await page.evaluate(() => Boolean(window.fdaiChatEngine)))) await page.addScriptTag({ url: "/assets/fdai-chat-engine.js" });
  const shown = (n) => page.waitForFunction((count) => document.querySelectorAll(".agent-ask-chip").length === count, n);
  const input = page.locator("#cdInput"), menu = page.locator("#fdaiAgentMenu"), chips = page.locator(".agent-ask-chip");
  const shot = (what) => (PICTURES ? page.screenshot({ path: path.join(PICTURES, `names-${lang}-${theme}-${width}-${what}.png`) }) : null);

  await page.locator('[data-mark="#"][data-agent-mention-for="cdInput"]').click();
  await menu.waitFor();
  assert.equal(await menu.getByRole("option").count(), 4, "the button shows the list at once");
  assert.ok(await menu.evaluate((el) => el.scrollWidth <= el.clientWidth), "long names stay inside");
  await shot("all");
  await page.keyboard.type("vm-web", { delay: 90 });
  await page.waitForFunction(() => document.querySelectorAll("#fdaiAgentMenu [role=option]").length === 3);
  await page.waitForTimeout(450);
  assert.equal(await menu.getByRole("option").count(), 3, "a late answer changes nothing");
  await page.keyboard.press("ArrowDown");
  await shot("found");
  await page.keyboard.press("Enter");
  assert.equal(await input.inputValue(), "#vm-web-1 ");
  await shown(1);
  await page.keyboard.type("#vm-web-1-");
  await menu.waitFor();
  assert.equal(await menu.getByRole("option").count(), 1);
  await menu.getByRole("option").click();
  await shown(2);
  await shot("chips");
  await chips.nth(1).getByRole("button").click();
  assert.equal(await input.inputValue(), "#vm-web-1 ");

  await page.keyboard.type("#12 CPU");
  await page.waitForTimeout(250);
  assert.ok(!searched.includes("12"), "a number is not a resource");
  const request = page.waitForRequest(/\/api\/v1\/chat\/(stream|messages)$/);
  await page.keyboard.press("Enter");
  await request;
  assert.equal(sent.length, 1);
  assert.deepEqual(sent[0].asked_resources, [{ id: ALL[1].id, name: "vm-web-1" }]);
  await shown(0);
  assert.deepEqual(errors, []);
  await page.close();
}

(async () => {
  const server = await startServer({ runtimeAssets: true });
  const origin = typeof server === "string" ? server : server.origin || `http://127.0.0.1:${(server.server || server).address().port}`;
  const browser = await loadPlaywright().chromium.launch();
  const failed = (await Promise.all(VIEWS.map((view) => check(browser, origin, view)
    .then(() => { console.log(`ok   ${view.join(" ")}`); return 0; }, (error) => { console.error(`FAIL ${view.join(" ")}\n${error.stack}`); return 1; })))).some(Boolean);
  await browser.close();
  process.exit(failed ? 1 : 0);
})();
