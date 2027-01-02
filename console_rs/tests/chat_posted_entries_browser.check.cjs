// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check of the posted entries in the chat: the state that was read last, the state now, what could not
// be read and where that is put right, an empty list and a failed one. All data here is invented.
//
// Run: node console_rs/tests/chat_posted_entries_browser.check.cjs [folder for pictures]. Exit codes: 0 = passed, 1 = failed.
const assert = require("node:assert/strict");
const path = require("node:path");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");

const PICTURES = process.argv[2];
const VIEWS = [["ko", "light", 1440, 900], ["en", "dark", 390, 844]];
const entry = (id, more) => ({
  id, at: "2026-12-30T01:20:00Z", name: "Jira", title: "결제 오류 원인과 조치", link: "https://jira.example.com/browse/OPS-12", key: "OPS-12", has_state: true,
  state_ko: "", state_en: "", done: false, checked_ms: 0, problem: "", connection: "1", ...more,
});

async function check(browser, origin, [lang, theme, width, height]) {
  const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 2 });
  page.setDefaultTimeout(10000);
  const errors = [], asked = [];
  const before = [
    entry("a", { state_ko: "진행 중", state_en: "In Progress" }),
    entry("b", { name: "contoso/shop", key: "42", title: "Disk is full", connection: "repo-a", link: "https://github.com/contoso/shop/issues/42" }),
    entry("c", { key: "OPS-13", title: "인증서 갱신", link: "javascript:alert(1)" }),
    entry("d", { name: "Confluence", key: "", title: "장애 보고서", has_state: false, link: "https://wiki.example.com/p/1" }),
    entry("e", { key: "OPS-9", title: "오래된 로그 정리", state_ko: "완료", state_en: "Done", done: true }),
  ];
  const checked = { checked_ms: Date.parse("2026-12-31T03:00:00Z") };
  const after = [{ ...before[0], ...checked, state_ko: "완료", state_en: "Done", done: true }, { ...before[1], ...checked, problem: "repository_no_access" }, { ...before[2], ...checked, problem: "reading_not_picked" }, before[3], { ...before[4], ...checked, problem: "timeout" }];
  let items = before, mode = "", release;
  const gate = new Promise((resolve) => { release = resolve; });
  page.on("pageerror", (error) => errors.push(error.message));
  await page.addInitScript(([l, t]) => {
    localStorage.setItem("fdai-console-browser-prefs", JSON.stringify({ lang: l }));
    localStorage.setItem("fdai-mockup-theme", t);
  }, [lang, theme]);
  await page.route(/\/api\/v1\/chat\/outside-entries/, async (route) => {
    const request = route.request();
    if (mode === "fail") return route.fulfill({ status: 503, json: { error: "entries_not_readable" } });
    if (request.method() === "POST") {
      asked.push(request.postDataJSON());
      if (mode === "unread") return route.fulfill({ status: 429, json: { error: "busy" } });
      if (asked.length === 1) await gate;
      items = after;
    }
    return route.fulfill({ json: { items: mode === "empty" ? [] : items, most: 50 } });
  });
  const ko = lang === "ko", phone = width < 820;
  const shot = (what) => (PICTURES ? page.screenshot({ path: path.join(PICTURES, `entries-${lang}-${theme}-${width}-${what}.png`) }) : null);
  const view = page.locator("#cdEntries"), rows = view.locator(".pe-row"), note = page.locator("#cdEntriesNote");
  const inside = async (what) => assert.ok(await view.evaluate((el) => el.scrollWidth <= el.clientWidth), `${what} fits`);
  const open = async () => {
    if (phone) await page.locator("#cdToggleLeftBtn").click();
    await page.locator("#cdEntriesBtn").click();
  };
  const back = () => page.locator("#cdEntriesBack").click();

  await page.goto(`${origin}/chat`);
  await page.waitForFunction(() => window.FdaiParts && window.fdaiTime);
  await open();
  await rows.nth(4).waitFor();
  assert.ok(page.url().endsWith("?view=entries"));
  // What was read last stands there while the services are asked.
  assert.match(await rows.nth(0).innerText(), ko ? /진행 중/ : /In Progress/);
  assert.match(await rows.nth(1).innerText(), ko ? /확인 중/ : /Checking/);
  assert.match(await note.innerText(), ko ? /확인하고 있습니다/ : /Checking/);
  release();
  await rows.nth(0).getByText(ko ? "완료" : "Done").waitFor();
  assert.deepEqual(asked, [{ all: false }]);
  assert.equal(await rows.nth(0).locator("a").getAttribute("href"), "https://jira.example.com/browse/OPS-12");
  assert.match(await rows.nth(1).innerText(), ko ? /확인 못 함[\s\S]*권한이 모자랍니다/ : /Not known[\s\S]*lacks the right/);
  assert.equal(await rows.nth(1).locator(".pe-why a").getAttribute("href"), "/governance/repositories");
  assert.equal(await rows.nth(2).locator(".pe-why a").getAttribute("href"), "/settings/integrations#slMcpList");
  assert.match(await rows.nth(1).locator(".pe-title").innerText(), /^#42 Disk is full/);
  assert.equal(await rows.nth(2).locator(".pe-title").innerText(), "OPS-13 인증서 갱신", "words of the team stay as they are");
  assert.equal(await rows.nth(2).locator("a.pe-title").count(), 0, "only a web address is a link");
  assert.doesNotMatch(await rows.nth(3).innerText(), /확인 못 함|Not known/);
  assert.match(await rows.nth(4).innerText(), ko ? /완료[\s\S]*마지막으로 읽은 상태/ : /Done[\s\S]*read last/);
  assert.match(await note.innerText(), ko ? /^상태를 모르는 글 2건\.$/ : /^State not known: 2\.$/);
  if (!ko) {
    const own = await view.locator(".rc-title, .rc-lead, .rc-note, .pe-state, .pe-text small, .pe-why").allInnerTexts();
    assert.doesNotMatch(own.join(" "), /[가-힣]/);
  }
  await inside("the list");
  await shot("list");

  await page.locator("#cdEntriesRead").click();
  await page.waitForFunction(() => document.getElementById("cdEntriesRead").getAttribute("aria-busy") !== "true");
  assert.deepEqual(asked.at(-1), { all: true });

  // The state now could not be read: the last one stays and the page says so.
  mode = "unread";
  await page.locator("#cdEntriesRead").click();
  await note.getByText(ko ? "지금 상태를 확인하지 못했습니다" : "could not be checked now").waitFor();
  assert.equal(await rows.count(), 5);

  await back();
  assert.deepEqual([await view.isVisible(), page.url().endsWith("/chat")], [false, true]);
  mode = "empty";
  await open();
  await view.getByText(ko ? "올린 글이 없습니다" : "Nothing posted yet").waitFor();
  assert.equal(await page.locator("#cdEntriesRead").isVisible(), false);
  await inside("the empty list");
  await shot("empty");
  await back();
  mode = "fail";
  await page.waitForTimeout(4100); // The shell gives the same answer again for four seconds.
  await open();
  await view.getByRole("alert").waitFor();
  mode = "";
  await view.getByRole("alert").getByRole("button").click();
  await rows.first().waitFor();

  // Another view takes its place.
  if (!phone) {
    await page.locator("#cdQueriesBtn").click();
    assert.deepEqual([await view.isVisible(), await page.locator("#cdQueries").isVisible()], [false, true]);
    await page.goBack();
    await rows.first().waitFor();
  }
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
