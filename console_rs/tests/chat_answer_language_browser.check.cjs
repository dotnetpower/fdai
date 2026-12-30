// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check: an English screen leaves a Korean question and its answer as they were written.
// Run: node console_rs/tests/chat_answer_language_browser.check.cjs
// Exit codes: 0 = passed, 1 = an assertion failed, 2 = needs-infrastructure (no Playwright or Chromium).
// All text is synthetic. It does not check a deployed server or a model.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { loadPlaywright } = require("./detail_panel_browser.check.cjs");

const JS = path.join(__dirname, "../assets/js");
const bundle = (dir) => fs.readdirSync(path.join(JS, dir)).filter((f) => f.endsWith(".js")).sort()
  .map((f) => fs.readFileSync(path.join(JS, dir, f), "utf8")).join("");
const QUESTION = "확인 필요";
const ANSWER = "중지됨\n\n| 상태 | 시각 |\n|---|---|\n| 중지됨 | 12월 29일 10:03:22 |\n| 확인 필요 | 2026년 12월 29일 10:03:22 |";

(async () => {
  const playwright = loadPlaywright();
  if (!playwright) { console.log("needs-infrastructure: Playwright is not installed"); process.exit(2); }
  const browser = await playwright.chromium.launch().catch((error) => { console.log(`needs-infrastructure: ${error.message}`); process.exit(2); });
  try {
    const page = await browser.newPage();
    await page.route("**/*", (route) => route.fulfill({ contentType: "text/html; charset=utf-8", body: '<!doctype html><html lang="ko"><body><p id="own">12월 29일 10:03:22</p><div id="chat"></div></body></html>' }));
    await page.goto("http://console.test/?lang=en");
    for (const dir of ["i18n-catalog", "i18n", "chat-engine"]) await page.addScriptTag({ content: bundle(dir) });
    await page.evaluate(([question, answer]) => {
      window.fdaiChatEngine.renderStoredTurn(document.getElementById("chat"), { user_message: question, assistant_answer: answer, followups: [question] }, {});
      // The smooth stream can cut a date in two text parts.
      const cut = document.createElement("p");
      cut.append("2026년 1", "2월 29일 10:03:22");
      document.querySelector("#chat .agent-prose").append(cut);
    }, [QUESTION, ANSWER]);
    await page.waitForTimeout(600);
    const seen = await page.evaluate(() => {
      const text = (css) => [...document.querySelectorAll(css)].map((n) => n.textContent);
      return { own: text("#own"), user: text(".chat-bubble-user"), cells: text(".chat-md-table td"), cut: text(".agent-prose > p"), follow: text(".ed-follow-text") };
    });
    assert.deepEqual(seen.own, ["Dec 29 10:03:22"], "the screen's own text is English");
    assert.deepEqual(seen.user, [QUESTION]);
    assert.deepEqual(seen.follow, [QUESTION]);
    assert.deepEqual(seen.cells, ["중지됨", "12월 29일 10:03:22", "확인 필요", "2026년 12월 29일 10:03:22"]);
    assert.deepEqual(seen.cut, ["중지됨", "2026년 12월 29일 10:03:22"]);
    console.log("chat answer language: passed");
  } finally {
    await browser.close();
  }
})().catch((error) => { console.error(error); process.exit(1); });
