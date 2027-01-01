// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check of the drawing of a connection and of the weighed causes under an answer: every step and every
// verdict in words, the blocked one in sight, both languages and a phone. All data here is invented.
//
// Run: node console_rs/tests/chat_connection_path_browser.check.cjs [folder for pictures]. Exit codes: 0 = passed, 1 = failed.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { loadPlaywright } = require("./detail_panel_browser.check.cjs");

const read = (name) => fs.readFileSync(path.join(__dirname, "..", name), "utf8");
const ENGINE = read("assets/js/fdai-chat-engine.js").split("\n").map((line) => {
  const part = line.trim().match(/^\/\* @include:\s*(\S+)\s*\*\/$/);
  return part ? read(`assets/${part[1]}`) : line;
}).join("\n");
const PICTURES = process.argv[2];
const step = (label_ko, label_en, is, names = "") => ({ label_ko, label_en, is, names });
const SURFACE = {
  schema_version: "fdai-ag-ui-v1", surface_id: "way-0", kind: "connection_path", title_ko: "연결 경로: 1개 단계에서 막힘", title_en: "Connection path: Blocked at 1 step",
  subtitle_ko: "TCP 5432 · 저장된 설정으로 계산, 시험 통신은 하지 않음", subtitle_en: "TCP 5432 · worked out from the settings, no test traffic was sent",
  payload: {
    from: { name: "vm-web-in-a-group-with-a-very-long-name-0001", address: "10.1.0.4" }, to: { name: "psql-orders", address: "10.2.0.9" },
    steps: [step("전원", "Power", "open", "vm-web-in-a-group-with-a-very-long-name-0001"), step("나가는 규칙", "Rules on the way out", "open", "nsg-web · AllowVnetOutBound"), step("네트워크 연결(피어링)", "Peering", "open"),
      step("방화벽 자체 규칙", "Rules of the firewall", "unknown"), step("들어오는 규칙", "Rules on the way in", "blocked", "nsg-data · deny-everything-from-the-web"), step("DNS 이름", "DNS name", "open")],
  },
};

const CAUSES = {
  schema_version: "fdai-ag-ui-v1", surface_id: "causes", kind: "cause_candidates", title_ko: "원인 후보 3개", title_en: "3 possible causes",
  subtitle_ko: "맞음 1 · 아님 1 · 모름 1", subtitle_en: "Confirmed 1 · Ruled out 1 · Not known 1",
  payload: { causes: [
    { cause: "psql-orders refuses vm-web", verdict: "yes", because: "nsg-data-with-a-very-long-name-that-must-wrap-somewhere denies TCP 5432 since 05:10." },
    { cause: "psql-orders", verdict: "no", because: "CPU 12%, 30 of 400 connections." }, { cause: "DNS", verdict: "unknown", because: "-" }] },
};

async function check(browser, [lang, theme, width]) {
  const page = await browser.newPage({ viewport: { width, height: 800 }, deviceScaleFactor: 2 });
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.route("**/*", (route) => {
    const at = new URL(route.request().url()).pathname;
    if (at === "/") {
      return route.fulfill({ contentType: "text/html", body: `<!doctype html><html lang="${lang}" data-theme="${theme}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width"><link rel="stylesheet" href="/a.css"></head>
<body><script>window.fdaiV1I18n = { isEn: () => ${lang === "en"} };</script><div class="chat-sidebar is-fullscreen" style="position:static;display:block;transform:none;width:100%;height:auto"><div class="chat-transcript"><div id="inner" class="chat-transcript-inner"></div></div></div><script src="/e.js"></script></body></html>` });
    }
    if (at === "/a.css") return route.fulfill({ contentType: "text/css", body: read("assets/css/fdai-console-shared.css") });
    if (at === "/e.js") return route.fulfill({ contentType: "application/javascript", body: ENGINE });
    return route.fulfill({ status: 404, body: "" });
  });
  await page.goto("https://console.example.com/");
  await page.evaluate((surface) => document.getElementById("inner").append(window.fdaiAgUiRenderer.renderDock([surface])), SURFACE);
  const rows = page.locator(".ed-way-step");
  assert.equal(await rows.count(), 8, "both ends and six steps");
  const blocked = page.locator(".ed-way-step.is-blocked");
  assert.match(await blocked.textContent(), lang === "ko" ? /들어오는 규칙.*막힘/ : /Rules on the way in.*Blocked/);
  assert.equal(await page.locator(".ed-way-step.is-after").count(), 2, "what lies behind the block is set apart");
  if (lang === "en") assert.doesNotMatch(await page.locator(".ed-agui-card").textContent(), /[가-힣]/);
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth && [...document.querySelectorAll(".ed-way-step")].every((row) => row.scrollWidth <= row.clientWidth)), "nothing is cut off");
  await page.evaluate((surface) => document.getElementById("inner").append(window.fdaiAgUiRenderer.renderDock([surface])), CAUSES);
  const verdicts = await page.locator(".ed-cause .ed-way-word").allTextContents();
  assert.deepEqual(verdicts, lang === "ko" ? ["맞음", "아님", "모름"] : ["Confirmed", "Ruled out", "Not known"]);
  assert.ok(await page.evaluate(() => [...document.querySelectorAll(".ed-cause")].every((row) => row.scrollWidth <= row.clientWidth)), "no cause is cut off");
  if (PICTURES) await page.screenshot({ path: path.join(PICTURES, `way-${lang}-${theme}-${width}.png`) });
  assert.deepEqual(errors, []);
  await page.close();
}

(async () => {
  const browser = await loadPlaywright().chromium.launch();
  const views = [["ko", "light", 1000], ["en", "dark", 1000], ["ko", "dark", 390]];
  const failed = (await Promise.all(views.map((view) => check(browser, view).then(() => { console.log(`ok   ${view.join(" ")}`); return 0; }, (error) => { console.error(`FAIL ${view.join(" ")}\n${error.stack}`); return 1; })))).reduce((a, b) => a + b, 0);
  await browser.close();
  process.exit(failed ? 1 : 0);
})();
