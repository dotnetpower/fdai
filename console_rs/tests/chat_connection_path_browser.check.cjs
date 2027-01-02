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

const call = (from, to, kind, is, n, failed, p95, before) => ({ from, to, kind, is, n, failed, p95, before });
const CALLS = {
  schema_version: "fdai-ag-ui-v1", surface_id: "calls-0", kind: "call_map", title_ko: "서비스 호출 지도: 실패하는 호출 2개, 느린 호출 1개", title_en: "Service calls: Failing calls: 2, slow: 1",
  subtitle_ko: "최근 3시간을 그 전 3시간과 비교", subtitle_en: "The last 3 hours beside the 3 hours before",
  payload: { calls: [
    call("orders", "psql-orders", "SQL", "failing", 1200, 240, 812, 11), call("web", "orders", "HTTP", "failing", 1200, 240, 900, 64), call("web", "search-with-a-very-long-name-that-must-wrap.internal.example.com", "HTTP", "slow", 80, 0, 2400, null),
    call("web", "cache:6379", "Redis", "fine", 54000, 2, 3, 3), call("orders", "orders", "HTTP", "fine", 10, 0, 5, 5), call("batch", "psql-orders", "SQL", "fine", 12, 0, 40, 41), call("psql-orders", "web", "HTTP", "fine", 1, 0, 4, null)] },
};

const part = (depth, name, what, start, ms, own, more = {}) => ({ depth, part: name, what, start, ms, own, failed: false, first_failed: false, slowest: false, code: "", ...more });
const FLOW = {
  schema_version: "fdai-ag-ui-v1", surface_id: "request-0", kind: "request_flow", title_ko: "요청 흐름: orders에서 실패", title_en: "Request: failed in orders",
  subtitle_ko: "01-02 10:00 시작 · 전체 2410 ms", subtitle_en: "Started 01-02 10:00 · 2410 ms in all",
  payload: { whole: 2410, steps: [part(0, "web", "GET /checkout", 0, 2410, 90, { failed: true, code: "500" }), part(1, "web", "HTTP orders-with-a-very-long-name-that-must-wrap.internal.example.com POST /api/orders/confirm", 40, 2320, 12.4, { failed: true }),
    part(2, "orders", "POST /api/orders/confirm", 46, 2300, 1850, { failed: true, first_failed: true, slowest: true, code: "500" }), ...Array.from({ length: 13 }, (_, n) => part(3, "orders", `SQL psql-orders SELECT ${n}`, 60 + n * 30, 28, 28)), part(9, "stock", "GET /stock", 2200, 3.2, 3.2)] },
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
  await page.evaluate((surface) => document.getElementById("inner").append(window.fdaiAgUiRenderer.renderDock([surface])), CALLS);
  assert.deepEqual(await page.locator(".ed-call .ed-way-word").allTextContents(), lang === "ko" ? ["실패", "실패", "느림", "정상", "정상", "정상", "정상"] : ["Failing", "Failing", "Slow", "Fine", "Fine", "Fine", "Fine"]);
  assert.match(await page.locator(".ed-call").first().textContent(), lang === "ko" ? /orders → psql-orders.*1,200건 · 실패 20% · 95%가 812 ms 안에 끝남 \(이전 11 ms\)/ : /orders → psql-orders.*1,200 calls · 20% failed · 95% within 812 ms \(before 11 ms\)/);
  assert.equal(await page.locator(".ed-calls-box").count(), 6, "each part is drawn once, also when calls go round");
  const boxes = await page.evaluate(() => [...document.querySelectorAll(".ed-calls-box")].map((box) => { const b = box.getBBox(); return [b.x, b.y, b.width, b.height]; }));
  assert.ok(boxes.every((a, i) => boxes.every((b, j) => i === j || a[0] + a[2] <= b[0] || b[0] + b[2] <= a[0] || a[1] + a[3] <= b[1] || b[1] + b[3] <= a[1])), "no part covers another");
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth && [...document.querySelectorAll(".ed-call")].every((row) => row.scrollWidth <= row.clientWidth)), "no call is cut off");
  if (lang === "en") assert.doesNotMatch(await page.locator(".ed-calls-frame, .ed-calls").allTextContents().then((all) => all.join("")), /[가-힣]/);
  await page.evaluate((surface) => document.getElementById("inner").append(window.fdaiAgUiRenderer.renderDock([surface])), FLOW);
  const flow = page.locator(".ed-trip-step");
  assert.match(await flow.nth(2).textContent(), lang === "ko" ? /orders POST.*500.*처음 실패.*2\.3초 \(자체 1\.9초\)|orders POST.*500.*처음 실패.*2\.3초 \(자체 1\.8초\)/ : /orders POST.*500.*Failed first.*2\.3 s \(own 1\.[89] s\)/);
  assert.equal(await page.locator(".ed-trip-step:visible").count(), 10, "a long request opens short");
  if (PICTURES) await page.locator(".ed-agui-card").last().screenshot({ path: path.join(PICTURES, `flow-${lang}-${theme}-${width}.png`) });
  await page.locator(".ed-agui-card").last().getByRole("button", { name: lang === "ko" ? "7단계 더 보기" : "Show 7 more steps" }).click();
  assert.equal(await page.locator(".ed-trip-step:visible").count(), 17);
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth && [...document.querySelectorAll(".ed-trip-step")].every((row) => row.scrollWidth <= row.clientWidth)
    && [...document.querySelectorAll(".ed-trip-bar")].every((bar) => bar.getBoundingClientRect().right <= bar.parentNode.getBoundingClientRect().right + 1)), "no step and no bar is cut off");
  if (lang === "en") assert.doesNotMatch((await flow.allTextContents()).join(""), /[가-힣]/);
  if (PICTURES) await page.locator(".ed-agui-card").nth(2).screenshot({ path: path.join(PICTURES, `calls-${lang}-${theme}-${width}.png`) });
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
