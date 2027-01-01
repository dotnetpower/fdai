// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check: a person leaves the chat while an answer is being written. The conversation list says
// so, another screen tells when it is finished, and a hidden tab gets a browser notification.
//
// Run: node console_rs/tests/chat_answer_ready_browser.check.cjs [folder for pictures]
// Exit codes: 0 = every assertion passed, 1 = an assertion failed, 2 = needs-infrastructure.
const assert = require("node:assert/strict");
const path = require("node:path");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");

const SHOTS = process.argv[2] || "";
const QUESTION = "실행 중이 아닌 가상 머신을 알려줘";
const event = (name, data) => `event: ${name}\ndata: ${JSON.stringify(data)}\n\n`;
const TURN = { request_id: "req-1", user_message: QUESTION, assistant_answer: "10대가 멈춰 있습니다.", recorded_at: new Date().toISOString(), measurement_status: "measured", citations: [] };
const OLD = { id: "conv-old", title: "지난 질문", display_title: "지난 질문", updated_at: new Date(Date.now() - 7200000).toISOString(), turn_count: 1, record_kind: "user_session" };

async function visit(browser, origin, { lang = "ko", width = 1440, permission = "default" } = {}) {
  const context = await browser.newContext({ viewport: { width, height: 900 } });
  const state = { finished: false, errors: [] };
  await context.addInitScript(([l, allowed]) => {
    localStorage.setItem("fdai-console-browser-prefs", JSON.stringify({ lang: l }));
    window.told = [];
    window.Notification = class {
      constructor(title, options) { window.told.push([title, options.body, options.tag]); }
      static permission = allowed;
      static requestPermission() { this.permission = "granted"; return Promise.resolve("granted"); }
      close() {}
    };
    window.hide = (hidden) => {
      Object.defineProperty(document, "hidden", { configurable: true, get: () => hidden });
      document.dispatchEvent(new Event("visibilitychange"));
    };
  }, [lang, permission]);
  await context.route("**/readyz", (r) => r.fulfill({ json: { operator_service_reachable: true, db_configured: true } }));
  await context.route("**/api/v1/live/pulse", (r) => r.fulfill({ contentType: "text/event-stream", body: event("pulse", { measurement_status: "measured" }) }));
  await context.route("**/api/v1/chat/**", async (r) => {
    const url = new URL(r.request().url());
    if (url.pathname.endsWith("/turns")) return r.fulfill({ json: { turns: state.finished && url.pathname.includes("conv-slow") ? [TURN] : [] } });
    if (url.pathname.endsWith("/sessions")) {
      const own = { ...OLD, id: "conv-slow", title: QUESTION, display_title: QUESTION, updated_at: new Date().toISOString() };
      return r.fulfill({ json: { sessions: state.finished ? [own, OLD] : [OLD], measurement_state: "measured" } });
    }
    return r.fulfill({ json: {} });
  });
  // The answer goes on for as long as the check wants, which a fixed reply cannot do.
  await context.addInitScript(([meta, done]) => {
    const asked = window.fetch;
    window.fetch = (input, init) => {
      if (!String(input?.url || input).includes("/api/v1/chat/stream")) return asked(input, init);
      const encoder = new TextEncoder();
      const body = new ReadableStream({ start(out) {
        out.enqueue(encoder.encode(meta));
        window.endAnswer = () => { out.enqueue(encoder.encode(done)); out.close(); };
      } });
      return Promise.resolve(new Response(body, { headers: { "content-type": "text/event-stream" } }));
    };
  }, [event("meta", { request_id: "req-1", session_id: "conv-slow", measurement_status: "measured" }),
    event("delta", { text: TURN.assistant_answer }) + event("done", { answer: TURN.assistant_answer, session_id: "conv-slow", request_id: "req-1", turn_index: 0, measurement_status: "measured", saved: true })]);
  const page = await context.newPage();
  page.setDefaultTimeout(15000);
  page.on("pageerror", (e) => state.errors.push(String(e)));
  await openChat(page, `${origin}/chat`);
  await page.waitForSelector(".cd-session-row", { state: "attached" });
  return { context, page, state };
}

// shell.rs adds the engine to the chat.
async function openChat(page, address) {
  await page.goto(address);
  if (!(await page.evaluate(() => Boolean(window.fdaiChatEngine)))) await page.addScriptTag({ url: "/assets/fdai-chat-engine.js" });
}

async function ask(page) {
  await page.fill("#cdInput, textarea:visible", QUESTION);
  await page.keyboard.press("Enter");
  await page.waitForFunction(() => window.fdaiAnswerReady.stateOf("conv-slow") === "writing");
}
const mark = (page) => page.locator('.cd-session-btn[data-session-id="conv-slow"] .cd-session-state');
// The list may be drawn again at any moment, so the words are awaited and not read once.
const marked = (page, words) => mark(page).filter({ hasText: words }).waitFor();
const shot = (page, name) => (SHOTS ? page.screenshot({ path: path.join(SHOTS, `answer-ready-${name}.png`) }) : null);

async function leaves(browser, origin, lang) {
  const { context, page, state } = await visit(browser, origin, { lang, permission: "granted" });
  const say = (ko, en) => (lang === "ko" ? ko : en);
  await ask(page);
  await marked(page, say("작성 중", "Writing"));
  await shot(page, `${lang}-writing`);

  // A reload loses the stream. The question stays, and the answer comes by itself.
  await openChat(page, `${origin}/chat/sessions/conv-slow`);
  await page.waitForSelector("[data-unfinished]");
  assert.match(await page.locator("[data-unfinished]").innerText(), new RegExp(QUESTION));
  await shot(page, `${lang}-unfinished`);
  state.finished = true;
  await page.waitForFunction(() => !document.querySelector("[data-unfinished]") && document.body.innerText.includes("10대가 멈춰"), null, { timeout: 15000 });

  // Another screen tells about it, and a link leads to it.
  state.finished = false;
  await page.evaluate((question) => window.fdaiAnswerReady.started("conv-slow", "req-1", question), QUESTION);
  await page.goto(`${origin}/overview/dashboard`);
  state.finished = true;
  await page.waitForSelector("#fdaiToast a");
  assert.match(await page.locator("#fdaiToast").innerText(), new RegExp(say("답변이 끝났습니다", "The answer is ready")));
  await shot(page, `${lang}-other-screen`);
  await openChat(page, `${origin}/chat`);
  await marked(page, say("새 답변", "New answer"));
  await page.click('.cd-session-btn[data-session-id="conv-slow"]');
  await mark(page).waitFor({ state: "detached" });
  assert.deepEqual(state.errors, []);
  await context.close();
}

async function hiddenTab(browser, origin) {
  const { context, page, state } = await visit(browser, origin);
  await ask(page);
  await page.click(".fdai-answer-offer");
  await page.waitForFunction(() => !document.querySelector(".fdai-answer-offer"));
  await page.evaluate(() => { window.hide(true); window.endAnswer(); });
  await page.waitForFunction(() => window.told.length);
  assert.deepEqual(await page.evaluate(() => window.told), [["답변이 끝났습니다", QUESTION, "fdai-answer-conv-slow"]]);
  await page.evaluate(() => window.hide(false));
  assert.equal(await page.evaluate(() => window.fdaiAnswerReady.stateOf("conv-slow")), "");
  assert.deepEqual(state.errors, []);
  await context.close();
}

async function watched(browser, origin) {
  const { context, page, state } = await visit(browser, origin, { width: 390, permission: "granted" });
  await ask(page);
  await page.evaluate(() => window.endAnswer());
  await page.waitForFunction(() => window.fdaiAnswerReady.stateOf("conv-slow") === "");
  assert.deepEqual(await page.evaluate(() => window.told), [], "an answer that is being watched is not told");
  assert.equal(await page.locator("#fdaiToast").count(), 0);
  assert.deepEqual(state.errors, []);
  await context.close();
}

(async () => {
  const playwright = loadPlaywright();
  if (!playwright) { console.log("needs-infrastructure: Playwright is not installed"); process.exit(2); }
  const server = await startServer({ runtimeAssets: true });
  const origin = `http://127.0.0.1:${server.address().port}`;
  const browser = await playwright.chromium.launch();
  let failed = 0;
  for (const [name, run] of [["ko", () => leaves(browser, origin, "ko")], ["en", () => leaves(browser, origin, "en")], ["a hidden tab", () => hiddenTab(browser, origin)], ["a watched answer", () => watched(browser, origin)]]) {
    try { await run(); console.log(`ok   ${name}`); } catch (error) { failed += 1; console.log(`FAIL ${name}: ${error.message.slice(0, 900)}`); }
  }
  await browser.close();
  server.close();
  process.exit(failed ? 1 : 0);
})();
