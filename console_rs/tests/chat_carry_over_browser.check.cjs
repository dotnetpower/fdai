// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check of moving regular checks, team procedures and saved queries to another installation: the file holds
// no people and no keys, what arrives is switched off, and a refused entry says why. All data here is invented.
//
// Run: node console_rs/tests/chat_carry_over_browser.check.cjs [folder for pictures]. Exit codes: 0 = passed, 1 = failed.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");

const PICTURES = process.argv[2];
const VIEWS = [["ko", "light", 1440, 900], ["en", "dark", 1440, 900], ["ko", "dark", 390, 844], ["en", "light", 390, 844]];

async function check(browser, origin, [lang, theme, width, height]) {
  const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 2 });
  page.setDefaultTimeout(10000);
  const errors = [], sent = [];
  const stored = {
    checks: [{ id: "c1", name: "Morning", question: "What is new?", lang: "en", cadence: "called", weekday: 0, day_of_month: 1, at: "09:00", timezone: "UTC", only_changes: false, until: "", max_runs: 0,
      enabled: true, session_id: "secret-session", address: "https://console.example/api/v1/outside-calls?check=c1", runs: [{ at_ms: 1, status: "done", summary: "private result" }] }],
    procedures: [{ id: "p1", name: "Late batch", words: ["batch"], resources: ["vm-batch-*"], steps: "1. Logs", on: true, incidents: true, severities: ["high"], by_name: "Ann", created_ms: 1 }],
    queries: [{ id: "q1", name: "Errors", about: "", target: "log-old", query: "AppTraces | take 5", hours: 24, blanks: [], by_name: "Ann", created_ms: 1 }],
  };
  page.on("pageerror", (error) => errors.push(error.message));
  await page.addInitScript(([l, t]) => {
    localStorage.setItem("fdai-console-browser-prefs", JSON.stringify({ lang: l }));
    localStorage.setItem("fdai-mockup-theme", t);
  }, [lang, theme]);
  await page.route(/\/api\/v1\/chat\/(checks|procedures|queries)/, (route) => {
    const request = route.request(), kind = new URL(request.url()).pathname.split("/")[4];
    if (request.method() === "GET") return route.fulfill({ json: { items: stored[kind], most: 30, timezones: ["UTC"], can_save: true, studies_on: true } });
    const body = request.postDataJSON();
    sent.push([kind, body]);
    if (kind === "queries" && !body.target) return route.fulfill({ status: 400, json: { error: "invalid_target" } });
    const item = { ...stored[kind][0], ...body, id: `new-${sent.length}` };
    stored[kind] = [...stored[kind], item];
    return route.fulfill({ status: 201, json: { item } });
  });
  const ko = lang === "ko", phone = width < 820;
  const shot = (what) => (PICTURES ? page.screenshot({ path: path.join(PICTURES, `carry-${lang}-${theme}-${width}-${what}.png`) }) : null);
  const view = page.locator("#cdProcedures"), panel = view.locator(".co-panel");
  const button = (name) => view.getByRole("button", { name, exact: true });
  const fits = async (what) => assert.ok(await view.evaluate((node) => node.scrollWidth <= node.clientWidth), `${what} fits`);
  const move = button(ko ? "다른 설치로 옮기기" : "Move to another installation");

  await page.goto(`${origin}/chat`);
  await page.waitForFunction(() => window.FdaiParts && window.fdaiTime);
  if (phone) await page.locator("#cdToggleLeftBtn").click();
  await page.locator("#cdProceduresBtn").click();
  await view.locator(".rc-card").first().waitFor();
  await move.click();
  await panel.locator(".co-part").nth(1).waitFor();
  assert.equal(await panel.getByRole("checkbox").count(), 3);
  if (!ko) assert.doesNotMatch(await panel.innerText(), /[가-힣]/);
  await fits("the panel");
  await shot("open");

  // The file holds what makes an entry and nothing about people, results or addresses.
  const [download] = await Promise.all([page.waitForEvent("download"), button(ko ? "내보내기" : "Export").click()]);
  assert.match(download.suggestedFilename(), /^fdai-chat-settings-\d{4}-\d\d-\d\d\.json$/);
  const text = fs.readFileSync(await download.path(), "utf8"), content = JSON.parse(text);
  assert.doesNotMatch(text, /Ann|secret-session|private result|outside-calls|"id"|"enabled"/);
  assert.deepEqual(["checks", "procedures", "queries"].map((key) => content[key].length), [1, 1, 1]);

  const choose = (value) => panel.locator("input[type=file]").setInputFiles({ name: "x.json", mimeType: "application/json", buffer: Buffer.from(typeof value === "string" ? value : JSON.stringify(value)) });
  await choose("not json");
  await panel.getByText(ko ? "FDAI에서 내보낸 파일이 아닙니다." : "This file was not exported by FDAI.").waitFor();
  await choose({ ...content, version: 2 });
  await panel.getByText(ko ? /더 새로운 FDAI/ : /newer FDAI/).waitFor();

  // What is here already stays unticked; added anyway it gets a name of its own.
  content.procedures.push({ ...content.procedures[0], name: "<b>Disk</b> full on the payment servers of the second region", on: true });
  content.queries[0] = { ...content.queries[0], name: "Slow calls", target: "" };
  await choose(content);
  const rows = panel.locator(".co-list li");
  await rows.nth(3).waitFor();
  assert.deepEqual(await rows.locator("input[type=checkbox]").evaluateAll((all) => all.map((input) => input.checked)), [false, false, true, true]);
  assert.match(await rows.nth(2).innerText(), /<b>Disk<\/b>/, "a name is text and never markup");
  await rows.nth(0).getByRole("checkbox").check();
  await fits("the preview");
  await shot("preview");
  await button(ko ? "3개 가져오기" : "Import 3").click();
  await rows.nth(3).getByText(ko ? "조회할 곳의 이름을 적어 주세요." : "Write the name of the place to read.").waitFor();
  await rows.nth(0).getByText("Morning (2)").waitFor();
  assert.deepEqual([sent[0][1].name, sent[0][1].enabled, sent[1][1].on], ["Morning (2)", false, false], "what runs by itself arrives switched off");
  assert.equal(await view.locator(".rc-card").count(), 2, "the list below is read again");
  await rows.nth(3).getByRole("textbox").fill("log-new");
  await shot("result");
  await button(ko ? "1개 가져오기" : "Import 1").click();
  await rows.nth(3).getByText(ko ? "추가함" : "Added", { exact: true }).waitFor();
  assert.deepEqual([sent.length, sent[3][1].target, sent[3][1].name], [4, "log-new", "Slow calls"], "what was added is not sent twice");
  await move.click();
  assert.equal(await panel.count(), 0);
  // The same button stands in the other two views.
  for (const id of ["cdChecks", "cdQueries"]) assert.equal(await page.locator(`#${id} [data-carry-over]`).count(), 1);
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
