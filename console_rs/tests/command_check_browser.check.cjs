// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check of the remarks below the Azure CLI commands of an answer.
//
// Run: node console_rs/tests/command_check_browser.check.cjs [folder for pictures]. Exit codes: 0 = passed, 1 = failed, 2 = no browser.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { loadPlaywright } = require("./detail_panel_browser.check.cjs");

const read = (name) => fs.readFileSync(path.join(__dirname, "..", name), "utf8");
const ENGINE = read("assets/js/fdai-chat-engine.js").split("\n").map((line) => {
  const part = line.trim().match(/^\/\* @include:\s*(\S+)\s*\*\/$/);
  return part ? read(`assets/${part[1]}`) : line;
}).join("\n");
const HOME = "https://console.example.com";
const ANSWER = "먼저 멈춘 서버를 켭니다.\n\n```bash\naz vm strat -g rg-app -n vm-1\n```\n\n그다음 확인합니다.\n\n```bash\naz vm show -g rg-app -n vm-1\n```\n\n```sql\nselect 1\n```\n";
const WRONG = { commands: 1, notes: [{ wrong: true, ko: "az vm strat 명령은 Azure CLI에 없습니다. az vm start일 수 있습니다.", en: "The Azure CLI has no command az vm strat. It may be az vm start." }, { wrong: false, ko: "FDAI가 관제하는 범위에 vm-1 리소스가 없습니다.", en: "FDAI does not know a resource vm-1 in its monitored scope." }] };
const answerOf = (block) => (block.includes("strat") ? WRONG : { commands: 1, notes: [] });

async function check(browser, lang, width, theme, answers) {
  const page = await browser.newPage({ viewport: { width, height: 800 } });
  const asked = [], errors = [];
  page.on("pageerror", (error) => errors.push(String(error)));
  await page.addInitScript((value) => { try { localStorage.setItem("fdai.locale", value); } catch (_e) { /* not this page */ } }, lang);
  await page.route("**/*", (route) => {
    const url = new URL(route.request().url());
    if (url.pathname === "/") return route.fulfill({ contentType: "text/html", body: `<!doctype html><html lang="${lang}" data-theme="${theme}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width"><link rel="stylesheet" href="/shared.css"></head><body><div class="chat-sidebar is-fullscreen" style="position:static;display:block;transform:none;width:100%;height:auto"><div id="box" class="chat-transcript"><div id="inner" class="chat-transcript-inner"></div></div></div><script src="/engine.js"></script></body></html>` });
    if (url.pathname === "/engine.js") return route.fulfill({ contentType: "application/javascript", body: ENGINE });
    if (url.pathname === "/shared.css") return route.fulfill({ contentType: "text/css", body: read("assets/css/fdai-console-shared.css") });
    if (url.pathname === "/api/v1/chat/check-commands") {
      asked.push(route.request().postDataJSON().blocks);
      return answers ? route.fulfill({ json: { blocks: route.request().postDataJSON().blocks.map(answerOf) } }) : route.fulfill({ status: 503, json: {} });
    }
    if (url.pathname === "/api/v1/chat/stream") {
      const events = [["meta", { session_id: "s" }], ["delta", { text: ANSWER }], ["done", { answer: ANSWER, session_id: "s", turn_index: 0, source: "example", measurement_status: "measured" }]];
      return route.fulfill({ contentType: "text/event-stream", body: events.map(([name, data]) => `event: ${name}\ndata: ${JSON.stringify(data)}\n\n`).join("") });
    }
    return route.fulfill({ status: 404, body: "" });
  });
  await page.goto(HOME);
  await page.evaluate(() => { window.fdaiChatEngine.streamTurn({ message: "q", transcriptEl: document.getElementById("inner"), scrollerEl: document.getElementById("box") }); });
  await page.waitForFunction(() => document.querySelectorAll(".chat-code-block").length === 3);
  for (let i = 0; i < 50 && asked.flat().length < 2; i += 1) await page.waitForTimeout(100);
  const notes = page.locator(".ed-cmd-notes:not([hidden])");
  if (answers) {
    await notes.first().waitFor();
    assert.equal(await notes.count(), 1, "a right command gets no remark");
    assert.match(await notes.textContent(), lang === "ko" ? /고쳐야 함az vm strat[\s\S]*확인 필요FDAI가/ : /Needs a fixThe Azure CLI[\s\S]*Check firstFDAI does not/);
    assert.equal(await notes.evaluate((list) => !!list.closest(".chat-code-block").textContent.match(/az vm strat -g/)), true);
  } else {
    await page.waitForTimeout(400);
    assert.equal(await notes.count(), 0);
  }
  assert.deepEqual([...new Set(asked.flat())], ["az vm strat -g rg-app -n vm-1", "az vm show -g rg-app -n vm-1"]);
  if (answers) assert.equal(asked.flat().length, 2, "each block is asked once");
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), "nothing is cut off");
  assert.deepEqual(errors, []);
  if (process.argv[2]) await page.screenshot({ path: path.join(process.argv[2], `command-${lang}-${width}-${theme}-${answers}.png`), fullPage: true });
  await page.close();
}

(async () => {
  const playwright = loadPlaywright();
  if (!playwright) process.exit(2);
  const browser = await playwright.chromium.launch();
  let failed = 0;
  for (const [lang, width, theme, answers] of [["ko", 1000, "light", true], ["en", 390, "dark", true], ["ko", 390, "light", false]]) {
    await check(browser, lang, width, theme, answers).then(() => console.log(`ok   ${lang} ${width} ${theme} ${answers}`), (error) => { failed += 1; console.log(`FAIL ${lang} ${width} ${answers}: ${error.stack}`); });
  }
  await browser.close();
  process.exit(failed ? 1 : 0);
})();
