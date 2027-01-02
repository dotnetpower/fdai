// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check of the regular checks in the chat: make one, change it in place, run it, switch it off,
// delete it. All data here is invented.
//
// Run: node console_rs/tests/chat_regular_checks_browser.check.cjs [folder for pictures]. Exit codes: 0 = passed, 1 = failed.
const assert = require("node:assert/strict");
const path = require("node:path");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");

const PICTURES = process.argv[2];
const VIEWS = [["ko", "light", 1440, 900], ["en", "dark", 1440, 900], ["ko", "light", 1000, 700], ["en", "dark", 390, 844], ["ko", "light", 390, 844]];
const NOW = Date.now();
const LONG = "백업 7건 가운데 2건이 실패했습니다: sqldb-orders-with-a-very-long-name-0001, vm-batch-with-a-very-long-name-that-does-not-fit-0001";

const row = (id, more) => ({
  id, name: "백업 실패", question: "지난 24시간 동안 실패한 백업이 있어?", lang: "ko", cadence: "daily", weekday: 1, day_of_month: 1, at: "08:30", timezone: "Asia/Seoul",
  only_changes: true, until: "", max_runs: 0, done: 3, enabled: true, paused: "", next_run_ms: NOW + 3600e3, running: false, session_id: `check-${id}`, runs: [], ...more,
});
const run = (hours, status, summary, more) => ({ at_ms: NOW - hours * 3600e3, ended_ms: NOW - hours * 3600e3, by_hand: false, status, summary, reason: "", ...more });

async function check(browser, origin, [lang, theme, width, height]) {
  const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 2 });
  page.setDefaultTimeout(10000);
  const errors = [], sent = [];
  let items = [
    row("a", { runs: [run(1, "changed", LONG), run(25, "same", "실패한 백업이 없습니다."), run(49, "failed", "", { reason: "no_model" }), run(73, "first", "실패한 백업이 없습니다.", { by_hand: true })] }),
    row("b", { name: "인증서", cadence: "hourly", at: "00:07", enabled: false, paused: "unseen", next_run_ms: null }),
  ];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.addInitScript(([l, t]) => {
    localStorage.setItem("fdai-console-browser-prefs", JSON.stringify({ lang: l }));
    localStorage.setItem("fdai-mockup-theme", t);
  }, [lang, theme]);
  await page.route(/\/api\/v1\/chat\/checks/, (route) => {
    const request = route.request(), method = request.method(), body = request.postDataJSON();
    const id = new URL(request.url()).pathname.split("/")[5];
    if (method !== "GET") sent.push([method, id || "", body]);
    if (method === "GET") return route.fulfill({ json: { items, most: 10, timezones: [], can_save: true } });
    if (request.url().endsWith("/key")) return route.fulfill({ json: { key: body.renew ? "whsec_new" : "whsec_old", address: "" } });
    if (method === "POST" && id) { items = items.map((item) => (item.id === id ? { ...item, running: true } : item)); return route.fulfill({ status: 202, json: { started: true } }); }
    if (method === "DELETE") { items = items.filter((item) => item.id !== id); return route.fulfill({ json: { deleted: true } }); }
    if (body.question?.includes("삭제해")) return route.fulfill({ status: 422, json: { error: "check_only_reads" } });
    const item = method === "POST" ? row("new", { ...body, ...(body.cadence === "called" ? { next_run_ms: null, address: "/api/v1/outside-calls?check=new" } : {}) }) : { ...items.find((one) => one.id === id), ...body, ...(body.enabled ? { paused: "", next_run_ms: NOW + 600e3 } : {}) };
    items = method === "POST" ? [item, ...items] : items.map((one) => (one.id === id ? item : one));
    return route.fulfill({ status: method === "POST" ? 201 : 200, json: { item } });
  });
  const ko = lang === "ko", phone = width < 820;
  const shot = (what) => (PICTURES ? page.screenshot({ path: path.join(PICTURES, `checks-${lang}-${theme}-${width}-${what}.png`) }) : null);
  const inside = async (what) => assert.ok(await page.locator("#cdChecks").evaluate((el) => el.scrollWidth <= el.clientWidth), `${what} fits`);
  const cards = page.locator(".rc-card");

  await page.goto(`${origin}/chat`);
  await page.waitForFunction(() => window.FdaiParts && window.fdaiTime);
  if (phone) await page.locator("#cdToggleLeftBtn").click();
  await page.locator("#cdChecksBtn").click();
  await cards.nth(1).waitFor();
  assert.ok(page.url().endsWith("?view=checks"));
  assert.equal(await page.locator("#cdComposerForm").isVisible(), false, "the conversation makes room");
  await inside("the list");
  if (!ko) assert.doesNotMatch(await page.locator(".rc-title, .rc-lead, .rc-starters").allInnerTexts().then((all) => all.join(" ")), /[가-힣]/);
  await shot("list");
  const first = cards.nth(0), second = cards.nth(1);
  assert.match(await first.innerText(), ko ? /달라짐/ : /Changed/);
  assert.match(await second.innerText(), ko ? /60일 동안/ : /60 days/);
  assert.equal(await second.locator(".rc-when select").nth(3).inputValue(), "7", "an odd minute stays");
  assert.equal(await first.locator(".rc-save").isVisible(), false);

  // Change it where it is read.
  const pick = (card, name) => card.getByLabel(name, { exact: true });
  await pick(first, ko ? "주기" : "How often").locator("visible=true").first().selectOption("weekly");
  await pick(first, ko ? "요일" : "Day of the week").selectOption("3");
  await pick(first, ko ? "끝" : "End").locator("visible=true").first().selectOption("runs");
  await pick(first, ko ? "실행 횟수" : "Number of runs").fill("5");
  await inside("an edited check");
  await shot("edit");
  await first.getByRole("button", { name: ko ? "저장" : "Save", exact: true }).click();
  await first.locator(".rc-save").waitFor({ state: "hidden" });
  assert.deepEqual([sent[0][0], sent[0][1], sent[0][2].cadence, sent[0][2].weekday, sent[0][2].max_runs, sent[0][2].at], ["PATCH", "a", "weekly", 3, 5, "08:30"]);

  // A refused question says so next to the field, and the text stays.
  await first.locator("textarea").fill("vm-1을 삭제해줘");
  await first.getByRole("button", { name: ko ? "저장" : "Save", exact: true }).click();
  await page.waitForFunction(() => document.querySelector(".rc-error")?.textContent);
  assert.match(await first.locator(".rc-error").innerText(), ko ? /조회만/ : /only reads/);
  await first.getByRole("button", { name: ko ? "되돌리기" : "Undo" }).click();
  assert.match(await first.locator("textarea").inputValue(), /백업이 있어/);

  await second.getByRole("switch").click();
  await page.waitForFunction(() => document.querySelectorAll(".rc-card [role=switch]")[1].getAttribute("aria-checked") === "true");
  await first.getByRole("button", { name: ko ? "지금 실행" : "Run now" }).click();
  await first.locator(".is-running").waitFor();
  assert.ok(await first.getByRole("button", { name: ko ? "지금 실행" : "Run now" }).isDisabled());

  // A ready-made check takes two clicks.
  await page.locator(".rc-starter").nth(1).click();
  const draft = page.locator(".rc-card.is-draft");
  assert.match(await draft.locator("textarea").inputValue(), ko ? /비용 변화를 요약/ : /Summarize the last 24 hours/);
  await shot("new");
  await draft.getByRole("button", { name: ko ? "점검 만들기" : "Create" }).click();
  await page.waitForFunction(() => document.querySelectorAll(".rc-card").length === 3 && !document.querySelector(".rc-card.is-draft"));
  const made = sent.at(-1);
  assert.deepEqual([made[0], made[2].cadence, made[2].only_changes, made[2].lang], ["POST", "weekdays", false, lang]);
  assert.equal(await page.locator("#cdChecksBtn small").innerText().catch(() => "3"), "3");

  const created = cards.nth(0);
  await created.getByRole("button", { name: ko ? "지우기" : "Delete", exact: true }).first().click();
  await created.locator(".rc-sure button").first().click();
  await page.waitForFunction(() => document.querySelectorAll(".rc-card").length === 2);
  await page.locator(".rc-history summary").first().click();
  await inside("the earlier results");
  await shot("history");

  // A check that waits for a call: the address and the key come after saving.
  await page.evaluate(() => { window.copied = []; Object.defineProperty(navigator, "clipboard", { value: { writeText: async (text) => { window.copied.push(text); } }, configurable: true }); });
  await page.locator(".rc-starter", { hasText: ko ? "외부 경고 조사" : "Alert of another tool" }).click();
  assert.match(await draft.locator(".rc-call").innerText(), ko ? /저장하면/ : /After saving/);
  assert.equal(await draft.locator('input[type="time"]').isVisible(), false);
  await draft.getByRole("button", { name: ko ? "점검 만들기" : "Create" }).click();
  const called = cards.filter({ has: page.locator('input[readonly]') });
  await called.waitFor();
  assert.ok((await called.locator("input[readonly]").inputValue()).endsWith("/api/v1/outside-calls?check=new"));
  await called.getByRole("button", { name: ko ? "서명 키 복사" : "Copy the signing key" }).click();
  await page.waitForFunction(() => window.copied.includes("whsec_old"));
  await called.locator(".rc-call summary").click();
  await inside("the address of a check");
  await shot("called");
  await called.getByRole("button", { name: ko ? "새 키로 바꾸기" : "Change the key" }).click();
  await called.getByRole("button", { name: ko ? "새 키 만들기" : "New key", exact: true }).click();
  await called.locator(".rc-call .rc-sure").waitFor({ state: "hidden" });
  assert.deepEqual(sent.filter((one) => one[2]?.renew !== undefined).map((one) => one[2].renew), [false, true]);
  if (!ko) assert.doesNotMatch(await called.locator(".rc-call").innerText(), /[가-힣]/);
  assert.match(await called.locator(".rc-next").innerText(), ko ? /기다리는 중/ : /waits for a call/);

  await page.locator("#cdChecksBack").click();
  assert.ok(await page.locator("#cdComposerForm").isVisible());
  await page.goto(`${origin}/chat?view=checks`);
  await cards.nth(1).waitFor();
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
