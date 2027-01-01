// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check of the saved log queries in the chat: save one from an answer, change it in place, run it,
// add one by hand, delete it, and switch to the regular checks and back. All data here is invented.
//
// Run: node console_rs/tests/chat_saved_queries_browser.check.cjs [folder for pictures]. Exit codes: 0 = passed, 1 = failed.
const assert = require("node:assert/strict");
const path = require("node:path");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");

const PICTURES = process.argv[2];
const VIEWS = [["ko", "light", 1440, 900], ["en", "dark", 1440, 900], ["ko", "dark", 390, 844], ["en", "light", 390, 844]];
const FULL = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-a/providers/microsoft.insights/components/appi-a";
const row = (id, more) => ({
  id, name: "결제 느린 요청", about: "응답이 2초를 넘은 요청", target: FULL, query: "requests\n| where name has '{app}' and duration > 2000\n| summarize count() by name", hours: 24,
  blanks: ["app"], by_name: "Ann", created_ms: 1, ...more,
});

async function check(browser, origin, [lang, theme, width, height]) {
  const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 2 });
  page.setDefaultTimeout(10000);
  const errors = [], sent = [];
  let items = [row("a"), row("b", { name: "재시작 로그", about: "", target: "log-a", query: "ContainerAppSystemLogs_CL | take 20", hours: 30, blanks: [] })];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.addInitScript(([l, t]) => {
    localStorage.setItem("fdai-console-browser-prefs", JSON.stringify({ lang: l }));
    localStorage.setItem("fdai-mockup-theme", t);
  }, [lang, theme]);
  await page.route(/\/api\/v1\/chat\/checks/, (route) => route.fulfill({ json: { items: [], most: 10, timezones: [], can_save: true } }));
  await page.route(/\/api\/v1\/chat\/queries/, (route) => {
    const request = route.request(), method = request.method(), body = request.postDataJSON();
    const id = new URL(request.url()).pathname.split("/")[5];
    if (method === "GET") return route.fulfill({ json: { items, most: 30, can_save: true } });
    sent.push([method, id || "", body]);
    if (method === "DELETE") { items = items.filter((item) => item.id !== id); return route.fulfill({ json: { deleted: true } }); }
    if (items.some((item) => item.id !== id && item.name === body.name)) return route.fulfill({ status: 409, json: { error: "name_taken" } });
    const item = method === "POST" ? row("new", { blanks: [], ...body }) : { ...items.find((known) => known.id === id), ...body };
    items = method === "POST" ? [item, ...items] : items.map((known) => (known.id === id ? item : known));
    return route.fulfill({ status: method === "POST" ? 201 : 200, json: { item } });
  });
  const ko = lang === "ko", phone = width < 820;
  const shot = (what) => (PICTURES ? page.screenshot({ path: path.join(PICTURES, `queries-${lang}-${theme}-${width}-${what}.png`) }) : null);
  const view = page.locator("#cdQueries"), cards = view.locator(".rc-card");
  const inside = async (what) => assert.ok(await view.evaluate((el) => el.scrollWidth <= el.clientWidth), `${what} fits`);
  const button = (place, name) => place.getByRole("button", { name, exact: true });

  await page.goto(`${origin}/chat`);
  await page.addScriptTag({ url: "/assets/fdai-chat-engine.js" });
  await page.waitForFunction(() => window.FdaiParts && window.fdaiTime);
  if (phone) await page.locator("#cdToggleLeftBtn").click();
  await page.locator("#cdQueriesBtn").click();
  await cards.nth(1).waitFor();
  assert.ok(page.url().endsWith("?view=queries"));
  assert.equal(await page.locator("#cdComposerForm").isVisible(), false, "the conversation makes room");
  if (!ko) assert.doesNotMatch(await view.locator(".rc-title, .rc-lead, .sq-hint, .rc-field > span").allInnerTexts().then((all) => all.join(" ")), /[가-힣]/);
  const first = cards.nth(0);
  const target = first.getByLabel(ko ? "로그가 있는 리소스" : "Resource that holds the logs", { exact: true });
  assert.equal(await target.inputValue(), "appi-a", "the name and not the address");
  assert.match(await first.locator(".sq-hint").innerText(), /: app$/);
  assert.equal(await cards.nth(1).locator("select").inputValue(), "30", "an odd period stays");
  assert.equal(await first.locator(".rc-save").isVisible(), false);
  await inside("the list");
  await shot("list");

  // Change it where it is read. The address behind the name stays.
  await first.getByLabel(ko ? "무엇을 답하는지" : "What it answers", { exact: true }).fill("새 설명");
  await button(first, ko ? "저장" : "Save").click();
  await first.locator(".rc-save").waitFor({ state: "hidden" });
  assert.deepEqual([sent[0][0], sent[0][2].about, sent[0][2].target], ["PATCH", "새 설명", FULL]);

  // The other view takes its place, and back.
  if (!phone) {
    await page.locator("#cdChecksBtn").click();
    assert.deepEqual([await view.isVisible(), await page.locator("#cdChecks").isVisible()], [false, true]);
    await page.goBack();
    await cards.first().waitFor();
    assert.deepEqual([await view.isVisible(), await page.locator("#cdChecks").isVisible(), await page.locator("#cdComposerForm").isVisible()], [true, false, false]);
  }

  // An answer hands its query over. A name that is taken is said at once, and nothing is lost.
  await page.evaluate((to) => window.dispatchEvent(new CustomEvent("fdai:save-query", { detail: { name: "재시작 로그", target: to, query: "exceptions | count", hours: 6 } })), FULL);
  const draft = view.locator(".rc-card.is-draft");
  await shot("draft");
  await button(draft, ko ? "쿼리 저장" : "Save the query").click();
  await draft.getByText(ko ? "같은 이름의 쿼리가 있습니다" : "Another query has this name").waitFor();
  await draft.locator(".rc-name").fill("예외 수");
  await button(draft, ko ? "쿼리 저장" : "Save the query").click();
  await draft.waitFor({ state: "detached" });
  assert.deepEqual(sent.at(-1)[2], { name: "예외 수", about: "", target: FULL, query: "exceptions | count", hours: 6 });
  assert.equal(await cards.count(), 3);

  await button(cards.nth(0), ko ? "지우기" : "Delete").first().click();
  await cards.nth(0).locator(".rc-sure button").first().click();
  await page.waitForFunction(() => document.querySelectorAll("#cdQueries .rc-card").length === 2);
  assert.deepEqual(sent.at(-1).slice(0, 2), ["DELETE", "new"]);

  // Running it puts the question with its blanks into the composer, and the person sends it.
  await button(cards.nth(0), ko ? "채팅에서 실행" : "Run in the chat").click();
  assert.equal(await view.isVisible(), false);
  const asked = await page.locator("#cdInput").inputValue();
  assert.match(asked, /"결제 느린 요청".* app: $/);

  // The evidence of an answer shows the query behind it and hands it over.
  await page.evaluate((to) => {
    const rail = window.fdaiChatEngine.createReferenceRail({});
    rail.el.id = "testRail";
    rail.el.style.cssText = "position:fixed;inset:60px 12px auto;z-index:9999;background:var(--cs-card)";
    document.body.append(rail.el);
    rail.ingestStep({ phase: "ontology_query", status: "done", title: "기록 조회", queries: [{ stage: "azure", title: "Azure", row_count: 3, summary: "s", log_query: { name: "예외", target: to, query: "exceptions | take 3", hours: 72 } }] });
  }, FULL);
  const rail = page.locator("#testRail");
  await rail.locator("button").first().click();
  await rail.locator("[data-ref-key]").click();
  await button(rail, ko ? "쿼리 저장" : "Save query").waitFor();
  await page.waitForTimeout(400);
  await shot("evidence");
  await button(rail, ko ? "쿼리 저장" : "Save query").click();
  await draft.waitFor();
  assert.deepEqual([await draft.locator(".rc-name").inputValue(), await draft.locator(".sq-text").inputValue(), await draft.locator("select").inputValue()], ["예외", "exceptions | take 3", "72"]);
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
