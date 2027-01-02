// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check of one question from several files to its report: attach files, add words while the answer
// is looked up, download the answer, send it, save it and refresh it. All data here is invented.
//
// Run: node console_rs/tests/chat_answer_delivery_browser.check.cjs [folder for pictures]. Exit codes: 0 = passed, 1 = failed.
const assert = require("node:assert/strict");
const path = require("node:path");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");

const PICTURES = process.argv[2];
const VIEWS = [["ko", "light", 1440, 900], ["en", "dark", 1440, 900], ["ko", "dark", 390, 844], ["en", "light", 390, 844]];
const ANSWER = "## 요약\n**2대**입니다 [1].\n\n| 이름 | CPU |\n|---|---|\n| vm-a | 91% |";
const CHART = { kind: "metric_line_chart", surface_id: "c1", title_ko: "CPU 추이", title_en: "CPU over time", payload: { unit: "%", axis_max: 100, slots: ["01-02 09:00", "01-02 10:00"], lines: [{ label: "vm-a", points: [{ at: "01-02 09:00", value: 40 }, { at: "01-02 10:00", value: 91 }] }] } };
const input = (key, ko, en, type, value, more) => ({ key: `arguments.${key}`, label_ko: ko, label_en: en, type, value, required: false, more: false, wide: false, ...more });
const outsideForm = (id, tool) => ({
  kind: "order", order: "outside_write", id: `outside-write-${id}`, title_ko: `GitHub에 올리기: ${tool}`, title_en: `Post to GitHub: ${tool}`, note_ko: "아래 내용이 그대로 저장됩니다.", note_en: "It is stored as it stands.",
  submit_ko: "GitHub에 올리기", submit_en: "Post to GitHub", endpoint: "/api/v1/chat/outside-writes", body: { tool: `1:${tool}`, hash: "h1", request_id: id },
  fields: [input("repo", "저장소 이름", "Repository", "text", "", { required: true }), input("title", "제목", "Title", "text", "VM count", { wide: true }), input("body", "본문", "Text", "textarea", ANSWER, { wide: true }), input("labels", "라벨", "Labels", "text", ""), input("milestone", "milestone", "milestone", "number", "", { more: true, min: 0, max: 99 })],
});
const report = (more) => ({ report_id: "rep-1", title: "VM이 몇 대야?", question: "VM이 몇 대야?", content: ANSWER, charts: [CHART], answered_at: "2027-01-01T00:00:00Z", recorded_at: "2027-01-01T00:00:00Z", can_refresh: true, ...more });

async function check(browser, origin, [lang, theme, width, height]) {
  const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 2 });
  page.setDefaultTimeout(10000);
  const errors = [], sent = [], asked = [], files = [];
  let reports = [report(), report({ report_id: "rep-2", title: "옛 보고서", question: undefined, can_refresh: false, charts: [] })];
  let finish = null, steered = [], refuse = true;
  page.on("pageerror", (error) => errors.push(error.message));
  await page.addInitScript(([l, t]) => {
    localStorage.setItem("fdai-console-browser-prefs", JSON.stringify({ lang: l }));
    localStorage.setItem("fdai-mockup-theme", t);
  }, [lang, theme]);
  await page.route(/\/api\/v1\/chat\//, async (route) => {
    const request = route.request(), url = new URL(request.url()), at = url.pathname.replace("/api/v1/chat/", ""), method = request.method();
    const json = (body, status = 200) => route.fulfill({ status, json: body });
    if (at === "analyze-attachment") {
      const name = decodeURIComponent(request.headers()["x-fdai-filename"]);
      files.push(name);
      return json({ ok: true, analysis_token: `t-${name}`, filename: name, summary: "s" });
    }
    if (at === "join-attachments") { sent.push([at, request.postDataJSON()]); return json({ ok: true, analysis_token: "joined", filename: "2", summary: "s" }); }
    if (at === "steer") { const body = request.postDataJSON(); steered = body.notes.map((one) => one.id); sent.push([at, body]); return json({ ok: true, waiting: steered }); }
    if (at === "stream") {
      asked.push(request.postDataJSON());
      if (asked.length === 1) await new Promise((done) => { finish = done; });
      const events = [["meta", { session_id: "s1" }], ["steered", { ids: steered }], ["delta", { text: ANSWER }], ["done", { answer: ANSWER, session_id: "s1", saved: true, turn_index: 0, source: "example", measurement_status: "measured", surfaces: [CHART] }]];
      return route.fulfill({ contentType: "text/event-stream", body: events.map(([name, data]) => `event: ${name}\ndata: ${JSON.stringify(data)}\n\n`).join("") });
    }
    if (at === "answer-channels") return json({ mail: true, teams: true, sender: "op***@example.com", can_send: true, most_recipients: 10 });
    if (at.endsWith("/send")) {
      sent.push([at, request.postDataJSON()]);
      if (refuse) { refuse = false; return json({ error: "mail_not_sent" }, 502); }
      return json({ sent: true });
    }
    if (at.endsWith("/outside-forms")) return json({ forms: [outsideForm(`r${sent.length}-issue`, "issue_write"), outsideForm(`r${sent.length}-comment`, "add_comment")], problems: [], connected: 1, can_send: true });
    if (at === "outside-writes") {
      const body = request.postDataJSON();
      sent.push([at, body]);
      if (body.arguments.repo === "secret") return json({ error: "holds_a_secret", input: "body" }, 422);
      if (body.arguments.repo === "slow") return json({ error: "outcome_unknown", name: "GitHub" }, 502);
      return json({ posted: true, name: "GitHub", link: "https://github.com/example/shop/issues/7", words: "" });
    }
    if (at.endsWith("/file")) { sent.push([at, url.search]); return route.fulfill({ contentType: "application/octet-stream", body: "PK" }); }
    if (at === "reports" && method === "POST") { sent.push([at, request.postDataJSON()]); return json({ saved: true, report_id: "rep-1", report: report() }); }
    if (at === "reports") return json({ count: reports.length, can_save: true, reports });
    if (at.endsWith("/refresh")) {
      const before = { content: reports[0].content, answered_at: reports[0].answered_at };
      reports = [report({ content: ANSWER.replace("2대", "3대"), answered_at: "2027-01-02T00:00:00Z", before }), reports[1]];
      return json({ report: reports[0] });
    }
    if (method === "DELETE") { reports = reports.filter((one) => !at.endsWith(one.report_id)); return json({ deleted: true }); }
    return route.fallback();
  });
  const ko = lang === "ko", phone = width < 820, say = (a, b) => (ko ? a : b);
  const shot = (what) => (PICTURES ? page.screenshot({ path: path.join(PICTURES, `delivery-${lang}-${theme}-${width}-${what}.png`) }) : null);
  const button = (place, name) => place.getByRole("button", { name, exact: true });
  const fits = async (place, what) => assert.ok(await place.evaluate((el) => el.scrollWidth <= el.clientWidth + 1), `${what} fits`);

  await page.goto(`${origin}/chat`);
  await page.addScriptTag({ url: "/assets/fdai-chat-engine.js" });
  await page.waitForFunction(() => window.FdaiParts && window.fdaiTime && window.fdaiAttachedFiles);

  // Two files and one of them taken away again, then another one.
  const pick = (names) => page.locator("#cdFileInput").setInputFiles(names.map((name) => ({ name, mimeType: "text/plain", buffer: Buffer.from("a,b\n1,2") })));
  await pick(["a.csv", "b.log"]);
  const chips = page.locator("#cdAttachedFiles .chat-attached-file");
  await chips.nth(1).waitFor();
  await chips.nth(1).getByRole("button").click();
  assert.equal(await chips.count(), 1);
  await pick(["c.json"]);
  await chips.nth(1).waitFor();
  await shot("files");
  await page.locator("#cdInput").fill("VM이 몇 대야?");
  await page.locator("#cdSendBtn").click();
  await page.waitForFunction(() => document.querySelector(".ed-turn, .ed-user"));
  while (!finish) await page.waitForTimeout(50);
  assert.deepEqual([files.sort(), sent[0][1].tokens], [["a.csv", "c.json"], ["t-a.csv", "t-c.json"]]);
  assert.equal(await chips.count(), 0, "the files went with the question");

  // Words that come while the answer is looked up.
  await page.locator("#cdInput").fill("어제만 봐줘");
  await page.locator("#cdInput").press("Enter");
  const added = page.locator("[data-added-words]");
  await added.waitFor();
  assert.ok(await page.locator("#cdSendBtn").evaluate((el) => el.getBoundingClientRect().right <= innerWidth), "the send button is in sight while the answer is looked up");
  assert.ok(await page.locator(".content-wrap").evaluate((el) => el.scrollWidth <= el.clientWidth), "the page does not move sideways");
  await shot("added");
  while (sent.length < 2) await page.waitForTimeout(50);
  assert.equal(sent[1][1].run_id, asked[0].run_id);
  assert.equal(sent[1][1].notes[0].text, "어제만 봐줘");
  finish();
  await page.getByText(say("조사에 반영함", "Taken into the look")).waitFor();
  const more = button(page.locator(".chat-action-bar").last(), say("더 보기", "More"));
  await more.waitFor();
  await page.waitForTimeout(600);
  assert.equal(asked.length, 1, "the added words are no question of their own");

  // The answer as a file.
  await more.click();
  await shot("menu");
  const [download] = await Promise.all([page.waitForEvent("download"), page.locator('[data-answer-delivery="docx"]:visible').click()]);
  assert.equal(download.suggestedFilename(), "VM이 몇 대야.docx");
  assert.deepEqual(sent.at(-1), ["sessions/s1/turns/0/file", `?format=docx&lang=${lang}`]);

  // By mail. A wrong address and a failure keep the form, and then it goes.
  await more.click();
  await page.locator('[data-answer-delivery="send"]:visible').click();
  const form = page.locator("[data-answer-send]");
  const to = form.locator("input[type=text]").first();
  await to.fill("ops");
  await button(form, say("메일 보내기", "Send the mail")).click();
  await form.getByText(say("메일 주소를 확인해", "Check the addresses")).waitFor();
  await to.fill("ops@example.com, dev@example.com");
  await form.locator("select").selectOption("docx");
  await fits(form, "the form");
  await shot("send");
  if (!ko) assert.doesNotMatch(await form.innerText(), /[가-힣]/);
  await button(form, say("메일 보내기", "Send the mail")).click();
  await form.getByText(say("메일 서버가 보내지 못했습니다", "The mail server could not send it")).waitFor();
  await button(form, say("메일 보내기", "Send the mail")).click();
  await form.waitFor({ state: "detached" });
  assert.deepEqual(sent.at(-1), ["sessions/s1/turns/0/send", { to: "mail", note: "", lang, recipients: ["ops@example.com", "dev@example.com"], format: "docx" }]);
  await more.click();
  await page.locator('[data-answer-delivery="send"]:visible').click();
  await form.getByText("Teams", { exact: true }).click();
  assert.equal(await to.isVisible(), false);
  await button(form, say("Teams로 보내기", "Send to Teams")).click();
  await form.waitFor({ state: "detached" });
  assert.equal(sent.at(-1)[1].to, "teams");

  // As an entry in another service. A form goes out once.
  const outside = page.locator("[data-outside-form]");
  const openOutside = async () => { await more.click(); await page.locator('[data-answer-delivery="outside"]:visible').click(); await outside.locator("form").waitFor(); };
  const repo = () => outside.getByLabel(say("저장소 이름", "Repository"));
  const post = () => button(outside, say("GitHub에 올리기", "Post to GitHub"));
  await openOutside();
  assert.equal(await outside.getByLabel("milestone").isVisible(), false, "what is rarely needed is folded");
  await fits(outside, "the form of a service");
  // The list scrolls smoothly, so the first field comes into sight after a moment.
  await page.waitForFunction((el) => { const r = el.getBoundingClientRect(); return document.elementFromPoint(r.x + 5, r.y + 5) === el; }, await repo().elementHandle(), { timeout: 3000 });
  await shot("outside");
  if (!ko) assert.doesNotMatch(await outside.innerText(), /[가-힣]/);
  await repo().fill("secret");
  await post().click();
  await outside.getByText(say("비밀번호나 키처럼 보이는", "looks like a password")).waitFor();
  await repo().fill("shop");
  await post().click();
  const made = outside.locator('a[href="https://github.com/example/shop/issues/7"]');
  await made.waitFor();
  assert.deepEqual([await made.getAttribute("target"), await post().isVisible()], ["_blank", false]);
  assert.deepEqual([sent.at(-1)[1].session_id, sent.at(-1)[1].arguments.title, sent.at(-1)[1].tool], ["s1", "VM count", "1:issue_write"]);
  await shot("outside-posted");
  await openOutside();
  await outside.locator("select").first().selectOption("1");
  await repo().fill("slow");
  await post().click();
  await outside.getByText(say("올라갔는지 알 수 없습니다", "not known whether the entry is there")).waitFor();
  assert.equal(await post().isVisible(), false, "it may be there already, so it is not sent again");
  assert.equal(sent.at(-1)[1].tool, "1:add_comment");
  await button(outside, say("닫기", "Close")).click();

  // Kept as a report, and brought up to date.
  await more.click();
  await page.locator("[data-save-live-report]:visible").click();
  await page.locator('a[href="/chat?view=reports"]').waitFor({ state: "attached" });
  assert.deepEqual([sent.at(-1)[1].turn_index, sent.at(-1)[1].lang], [0, lang]);
  await page.keyboard.press("Escape");
  if (phone) await page.locator("#cdToggleLeftBtn").click();
  await page.locator("#cdReportsBtn").click();
  const view = page.locator("#cdReports"), cards = view.locator(".rc-card");
  await cards.nth(1).waitFor();
  await shot("reports");
  assert.equal(await button(cards.nth(1), say("새로 고치기", "Refresh")).isVisible(), false, "without its question nothing can be read again");
  await button(cards.nth(0), say("새로 고치기", "Refresh")).click();
  await cards.nth(0).getByText("3대").waitFor();
  assert.equal(await cards.nth(0).locator('[data-agui-kind="metric_line_chart"]').count(), 1);
  await cards.nth(0).locator(".sr-before summary").click();
  await cards.nth(0).getByText("2대").waitFor();
  await fits(view, "the reports");
  await shot("refreshed");
  if (!ko) assert.doesNotMatch(await view.locator(".rc-title, .rc-lead, .rc-actions, .sr-when, summary").allInnerTexts().then((all) => all.join(" ")), /[가-힣]/);
  await button(cards.nth(1), say("지우기", "Delete")).first().click();
  await cards.nth(1).locator(".rc-sure button").first().click();
  await page.waitForFunction(() => document.querySelectorAll("#cdReports .rc-card").length === 1);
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
