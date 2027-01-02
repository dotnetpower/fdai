// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check of the team procedures in the chat: start from an example, save it, look at the past incidents it
// would catch, try it with a question and read the score, switch it off, change and delete it. Then a learned fact is kept as a note. All data here is invented.
//
// Run: node console_rs/tests/chat_procedures_browser.check.cjs [folder for pictures]. Exit codes: 0 = passed, 1 = failed.
const assert = require("node:assert/strict");
const path = require("node:path");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");

const PICTURES = process.argv[2];
const VIEWS = [["ko", "light", 1440, 900], ["en", "dark", 1440, 900], ["ko", "dark", 390, 844], ["en", "light", 390, 844]];

async function check(browser, origin, [lang, theme, width, height]) {
  const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 2 });
  page.setDefaultTimeout(10000);
  const errors = [], sent = [];
  let items = [{ id: "a", name: "야간 배치 지연", words: ["batch"], resources: ["vm-batch-*"], steps: "1. 로그", on: true, incidents: true, severities: ["critical", "high"], by_name: "Ann", created_ms: 1 }];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.addInitScript(([l, t]) => {
    localStorage.setItem("fdai-console-browser-prefs", JSON.stringify({ lang: l }));
    localStorage.setItem("fdai-mockup-theme", t);
  }, [lang, theme]);
  await page.route(/\/api\/v1\/chat\/(checks|queries)/, (route) => route.fulfill({ json: { items: [], most: 10, timezones: [], can_save: true } }));
  let trials = null;
  const STATES = [
    { status: "running", at: "before" },
    { status: "done", against: "none", fits: false, before: "The cause is **unknown**.", after: "| Look | Shown |\n|---|---|\n| Logs | 12 errors |",
      score: { before: 20, after: 70, steps: ["Read the slowest calls of web-shop-with-a-very-long-name-0123456789", "Look at the database"], points: [["no", "fully"], ["no", "partly"], ["partly", "fully"], ["no", "fully"], ["fully", "fully"], ["no", "no"]] } },
  ];
  await page.route(/\/api\/v1\/chat\/procedures/, (route) => {
    const request = route.request(), method = request.method(), body = request.postDataJSON();
    const id = new URL(request.url()).pathname.split("/")[5];
    if (method === "GET" && id === "trials") return route.fulfill({ json: STATES[Math.min(trials.looks++, 1)] });
    if (method === "GET") return route.fulfill({ json: { items, most: 30, can_save: true, studies_on: false } });
    sent.push([method, id || "", body]);
    if (id === "trials") {
      if (body.question.includes("busy")) return route.fulfill({ status: 429, json: { error: "trial_running" } });
      trials = { asked: body, looks: 0 };
      return route.fulfill({ status: 202, json: { trial: "t-1" } });
    }
    if (id === "past-incidents") {
      const found = [{ incident: "i-1", number: "INC-1", title: "Payment \"timeout\"", resource: "web-shop", severity: "high", opened_at: "2026-12-30T01:02:03Z" }];
      return route.fulfill({ json: { days: 30, looked_at: 42, count: body.words.includes("none") ? 0 : 1, items: body.words.includes("none") ? [] : found } });
    }
    if (method === "DELETE") { items = items.filter((item) => item.id !== id); return route.fulfill({ json: { deleted: true } }); }
    if (items.some((item) => item.id !== id && item.name === body.name)) return route.fulfill({ status: 409, json: { error: "name_taken" } });
    const item = method === "POST" ? { id: "new", on: true, by_name: "", created_ms: 2, ...body } : { ...items.find((known) => known.id === id), ...body };
    items = method === "POST" ? [item, ...items] : items.map((known) => (known.id === id ? item : known));
    return route.fulfill({ status: method === "POST" ? 201 : 200, json: { item } });
  });
  const notes = [];
  await page.route(/\/api\/v1\/settings\/memory/, (route) => {
    notes.push(route.request().postDataJSON());
    return route.fulfill(notes.length === 1 ? { status: 403, json: { error: "no" } } : { json: { persisted: true } });
  });
  const ko = lang === "ko", phone = width < 820;
  const shot = (what) => (PICTURES ? page.screenshot({ path: path.join(PICTURES, `procedures-${lang}-${theme}-${width}-${what}.png`) }) : null);
  const view = page.locator("#cdProcedures"), cards = view.locator(".rc-card");
  const button = (place, name) => place.getByRole("button", { name, exact: true });
  const fits = async (what) => assert.ok(await view.evaluate((node) => node.scrollWidth <= node.clientWidth), `${what} fits`);

  await page.goto(`${origin}/chat`);
  await page.waitForFunction(() => window.FdaiParts && window.fdaiTime);
  await page.addScriptTag({ url: "/assets/fdai-chat-engine.js" });
  if (phone) await page.locator("#cdToggleLeftBtn").click();
  await page.locator("#cdProceduresBtn").click();
  await cards.first().waitFor();
  assert.ok(page.url().endsWith("?view=procedures"));
  assert.equal(await page.locator("#cdComposerForm").isVisible(), false, "the conversation makes room");
  if (!ko) assert.doesNotMatch((await view.locator(".rc-title, .rc-lead, .rc-starters, .sq-hint, .rc-field > span, .pr-box").allInnerTexts()).join(" "), /[가-힣]/);
  assert.equal(await cards.first().locator(".rc-save").isVisible(), false);
  assert.ok(await cards.first().getByText(ko ? /자동 조사를 켜야/ : /automatic studies are on/).isVisible(), "a switched off study is said");
  await fits("the list");
  await shot("list");

  // From an example: the conditions show at once which incidents they catch, and a test needs it saved.
  await view.locator(".rc-starter").nth(1).click();
  const draft = view.locator(".rc-card.is-draft");
  const words = draft.getByLabel(ko ? "질문이나 인시던트에 있는 단어" : "Words in the question or incident", { exact: true });
  assert.match(await words.inputValue(), /timeout/);
  await draft.locator(".pr-past > summary").click();
  await draft.locator(".pr-past li").waitFor();
  await draft.locator(".pr-past li button").click();
  const question = draft.getByLabel(ko ? "시험할 질문" : "Question for the trial", { exact: true });
  assert.match(await question.inputValue(), ko ? /^이 인시던트의 원인을 조사해줘\. 리소스 web-shop, 제목 "Payment timeout"/ : /^Find the cause of this incident\. Resource web-shop, title "Payment timeout"/);
  await question.fill("why is web-shop busy?");
  await button(draft, ko ? "시험하기" : "Try it").click();
  await draft.getByText(ko ? "다른 시험이 진행 중입니다" : "Another trial is running").waitFor();
  await question.fill("why is web-shop slow?");
  await button(draft, ko ? "시험하기" : "Try it").click();
  await draft.locator(".pr-scores").waitFor();
  assert.match(trials.asked.steps, /^1\. /);
  assert.deepEqual([trials.asked.id, trials.asked.question], ["", "why is web-shop slow?"]);
  assert.match(await draft.locator(".pr-verdict").innerText(), ko ? /^50점 좋아졌습니다\. 절차 없이 20, 이 절차로 70/ : /^Better by 50 points\. Without the procedure 20, with this procedure 70/);
  assert.equal(await draft.locator(".pr-scores tbody tr").count(), 6);
  await draft.locator(".pr-trial-result details summary").last().click();
  assert.ok(await draft.locator(".pr-trial-result table").last().isVisible(), "the answer is drawn");
  await fits("a trial");
  await draft.locator(".pr-trial").scrollIntoViewIfNeeded();
  await shot("trial");
  await words.fill("none");
  await draft.getByText(ko ? "인시던트 42건 중 0건이 맞습니다." : "0 of 42 incidents match.").waitFor();
  await words.fill(ko ? "느림, timeout" : "slow, timeout");
  await draft.locator(".pr-past li").waitFor();
  await draft.getByLabel(ko ? "맞는 인시던트가 생기면 FDAI가 먼저 조사" : "FDAI looks first when a matching incident opens").check();
  await shot("draft");
  await fits("a draft");
  await button(draft, ko ? "절차 저장" : "Save the procedure").click();
  await draft.waitFor({ state: "detached" });
  const made = sent.filter(([method, id]) => method === "POST" && !id).at(-1)[2];
  assert.deepEqual([made.words, made.incidents, made.severities], [ko ? ["느림", "timeout"] : ["slow", "timeout"], true, ["critical", "high"]]);
  assert.match(made.steps, /^1\. .*\n2\. /);

  // Change it where it is read, and a name that is taken is said at its place.
  const first = cards.first();
  await first.locator(".rc-name").fill("야간 배치 지연");
  await button(first, ko ? "저장" : "Save").click();
  await first.getByText(ko ? "같은 이름의 절차가 있습니다" : "Another procedure has this name").waitFor();
  await button(first, ko ? "되돌리기" : "Undo").click();
  await first.locator(".rc-save").waitFor({ state: "hidden" });
  await first.getByRole("switch").click();
  await page.waitForFunction(() => document.querySelector("#cdProcedures .rc-card .cs-switch").getAttribute("aria-checked") === "false");
  assert.deepEqual(sent.filter(([method]) => method === "PATCH").at(-1), ["PATCH", "new", { on: false }]);

  await first.locator(".pr-past li button").click();
  assert.match(await first.locator(".pr-trial textarea").inputValue(), /web-shop/, "a saved one is tried in its place");
  assert.ok(await view.isVisible());

  if (!phone) {
    await page.locator("#cdQueriesBtn").click();
    assert.deepEqual([await view.isVisible(), await page.locator("#cdQueries").isVisible()], [false, true]);
    await page.goBack();
    await first.waitFor();
    await button(first, ko ? "지우기" : "Delete").first().click();
    await first.locator(".rc-sure button").first().click();
    await page.waitForFunction(() => document.querySelectorAll("#cdProcedures .rc-card").length === 1);
    // The card that is left may look for its incidents at the same moment.
    assert.deepEqual(sent.filter(([method]) => method === "DELETE").map(([, id]) => id), ["new"]);
  }

  // What a look taught is offered once, may be corrected, and is kept only when the person saves it.
  await page.goto(`${origin}/chat`);
  await page.addScriptTag({ url: "/assets/fdai-chat-engine.js" });
  await page.waitForFunction(() => window.fdaiAgUiRenderer && window.fdaiLesson);
  const draw = (id) => page.evaluate((surfaceId) => {
    const frame = document.createElement("div");
    frame.id = surfaceId;
    frame.style.cssText = "position:fixed;inset:80px 12px auto;z-index:9999;background:var(--cs-card)";
    frame.append(window.fdaiAgUiRenderer.renderDock([{ surface_id: surfaceId, kind: "lesson", title_ko: "메모로 남길까요?", title_en: "Keep this as a note?", subtitle_ko: "", subtitle_en: "", payload: { text: "web-shop writes its logs to log-b.", target: "web-shop" } }]) || "");
    document.body.append(frame);
  }, id);
  await draw("lessonOne");
  const lesson = page.locator("#lessonOne");
  await lesson.locator("textarea").fill("web-shop writes its logs to log-b, not to log-a.");
  await button(lesson, ko ? "메모로 저장" : "Save as a note").click();
  await lesson.getByText(ko ? "권한이 없습니다" : "do not have permission").waitFor();
  await shot("lesson");
  await button(lesson, ko ? "메모로 저장" : "Save as a note").click();
  await lesson.getByRole("link").waitFor();
  assert.deepEqual(notes[1], { scope: "resource", scope_ref: "web-shop", body: "web-shop writes its logs to log-b, not to log-a.", ttl_days: 90 });
  await draw("lessonTwo");
  assert.equal(await page.locator("#lessonTwo textarea").count(), 0, "what is settled is not asked again");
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
