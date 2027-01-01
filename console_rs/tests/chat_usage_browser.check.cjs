// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check of the usage and the scores of the own conversations: low scores first, the totals by who
// started them, the other lists, the file, and the way to a conversation. All data here is invented.
//
// Run: node console_rs/tests/chat_usage_browser.check.cjs [folder for pictures]. Exit codes: 0 = passed, 1 = failed.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");

const PICTURES = process.argv[2];
const VIEWS = [["ko", "light", 1440, 900], ["en", "dark", 1440, 900], ["ko", "dark", 390, 844], ["en", "light", 390, 844]];
const used = (calls, input, output, cost, unpriced = 0) => ({ calls, input_tokens: input, output_tokens: output, cost_usd: cost, unpriced_calls: unpriced });
const item = (id, origin, score, reason, more) => ({
  session_id: id, origin, title: `title ${id}`, first_question: `first ${id}`, last_question: `last ${id}`, questions: 3, last_at: "2027-01-01T03:00:00Z", score, reason, used: used(4, 12000, 800, 0.0231), ...more,
});
const DATA = {
  days: 30, low: 3,
  totals: [{ origin: "person", conversations: 3, questions: 9, used: used(20, 90000, 6000, 1.2345, 2) }, { origin: "check", conversations: 1, questions: 30, used: used(60, 50000, 2000, null, 60) }],
  items: [
    item("s1", "person", 4, "checked"),
    item("s2", "person", 1, "voted_down", { title: null, first_question: "=cmd 지운 대화의 질문" }),
    item("s3", "person", 3, "no_record", { used: used(0, 0, 0, 0) }),
    item("check-1", "check", 4, "checked", { title: "아침 점검", used: used(60, 50000, 2000, null, 60) }),
  ],
};

async function check(browser, origin, [lang, theme, width, height]) {
  const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 2 });
  page.setDefaultTimeout(10000);
  const errors = [];
  let isBroken = true;
  page.on("pageerror", (error) => errors.push(error.message));
  await page.addInitScript(([l, t]) => {
    localStorage.setItem("fdai-console-browser-prefs", JSON.stringify({ lang: l }));
    localStorage.setItem("fdai-mockup-theme", t);
  }, [lang, theme]);
  await page.route(/\/api\/v1\/chat\/(checks|queries)/, (route) => route.fulfill({ json: { items: [], most: 10, timezones: [], can_save: true } }));
  await page.route(/\/api\/v1\/chat\/usage/, (route) => (isBroken ? route.fulfill({ status: 503, json: { error: "usage_not_readable" } }) : route.fulfill({ json: DATA })));
  const ko = lang === "ko", phone = width < 820;
  const view = page.locator("#cdUsage"), rows = view.locator(".fp-row");
  const shot = (what) => (PICTURES ? page.screenshot({ path: path.join(PICTURES, `usage-${lang}-${theme}-${width}-${what}.png`) }) : null);
  const chip = (name) => view.locator(".fp-chip").filter({ hasText: name });

  await page.goto(`${origin}/chat`);
  await page.waitForFunction(() => window.FdaiParts && window.fdaiTime);
  if (phone) await page.locator("#cdToggleLeftBtn").click();
  await page.locator("#cdUsageBtn").click();
  // A failure says so and can be tried again.
  await view.locator(".fp-state button").waitFor();
  assert.equal(await page.locator("#cdUsageCsv").isDisabled(), true);
  isBroken = false;
  await view.locator(".fp-state button").click();
  await rows.nth(1).waitFor();
  assert.ok(page.url().endsWith("?view=usage"));
  assert.equal(await page.locator("#cdComposerForm").isVisible(), false, "the conversation makes room");

  // The low ones come first. A deleted conversation keeps its question and opens nothing.
  assert.equal(await rows.count(), 2);
  assert.match(await rows.nth(0).innerText(), ko ? /1점[\s\S]*=cmd[\s\S]*도움이 안 됐다고 평가함 · 질문 3개[\s\S]*지운 대화[\s\S]*토큰 12,800 · \$0\.02/ : /1 of 5[\s\S]*Rated as not helpful · 3 questions[\s\S]*Deleted conversation[\s\S]*12,800 tokens · \$0\.02/);
  assert.equal(await rows.nth(0).getAttribute("href"), null);
  assert.equal(await rows.nth(1).getAttribute("href"), "/chat/sessions/s3");
  const figures = await view.locator(".fp-figure").allInnerTexts();
  assert.match(figures[0], ko ? /\$1\.23 이상/ : /\$1\.23 or more/);
  assert.match(figures[1], ko ? /가격 미확인/ : /Price unknown/, "an unknown price is no zero");
  if (!ko) assert.doesNotMatch((await view.innerText()).replace(/=cmd.*/, ""), /[가-힣]/);
  assert.ok(await view.evaluate((el) => el.scrollWidth <= el.clientWidth), "it fits");
  await shot("low");

  await chip(ko ? "전체" : "All").click();
  assert.equal(await rows.count(), 4);
  await chip(ko ? "정기 점검" : "Regular checks").click();
  assert.equal(await rows.count(), 1);
  await chip(ko ? "전체" : "All").click();
  await shot("all");

  const [file] = await Promise.all([page.waitForEvent("download"), page.locator("#cdUsageCsv").click()]);
  const lines = fs.readFileSync(await file.path(), "utf8").split("\r\n");
  assert.equal(lines.length, 5);
  assert.match(lines[2], /,'=cmd/, "a cell never starts a formula");
  assert.match(lines[4], /,60,50000,2000,,60$/, "an unknown cost stays empty");

  // The other view takes its place, and back.
  if (!phone) {
    await page.locator("#cdQueriesBtn").click();
    assert.deepEqual([await view.isVisible(), await page.locator("#cdQueries").isVisible()], [false, true]);
    await page.goBack();
    await rows.nth(1).waitFor();
  }
  await page.locator("#cdUsageBack").click();
  assert.deepEqual([await view.isVisible(), await page.locator("#cdComposerForm").isVisible()], [false, true]);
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
