// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check of a calculation under an answer: the tables, more rows, the file with every row, and the
// program, in both languages and on a phone. All data here is invented.
//
// Run: node console_rs/tests/chat_calculation_browser.check.cjs [folder for pictures]. Exit codes: 0 = passed, 1 = failed.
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
const SURFACE = {
  schema_version: "fdai-ag-ui-v1", surface_id: "calculation-0", kind: "calculation", title_ko: "계산 결과", title_en: "Calculation",
  subtitle_ko: "네트워크가 없는 닫힌 공간에서 계산했습니다", subtitle_en: "Calculated in a closed space without a network",
  payload: {
    program: "const rows = rowsOf(0);\nreturn { tables: [{ title: 'Forecast', columns: ['day', 'usd'], rows }] };",
    tables: [
      { title: "Forecast", columns: ["day", "usd", "a column with a very long name that has to go somewhere"], rows: Array.from({ length: 130 }, (_, n) => [`2027-02-${n}`, `${n * 3}.5`, n ? "" : "<b>x</b>"]), total_rows: 4200 },
      { title: "Sum", columns: ["usd"], rows: [["99"]], total_rows: 1 },
    ],
  },
};

async function check(browser, [lang, theme, width]) {
  const page = await browser.newPage({ viewport: { width, height: 900 }, deviceScaleFactor: 2 });
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.route("**/*", (route) => {
    const at = new URL(route.request().url()).pathname;
    if (at === "/") {
      return route.fulfill({ contentType: "text/html", body: `<!doctype html><html lang="${lang}" data-theme="${theme}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width"><link rel="stylesheet" href="/a.css"></head>
<body><script>window.fdaiV1I18n = { isEn: () => ${lang === "en"} }; window.files = []; window.fdaiExportTableCsv = (rows, name) => window.files.push([rows.length, rows[0][0], name]);</script><div class="chat-sidebar is-fullscreen" style="position:static;display:block;transform:none;width:100%;height:auto"><div class="chat-transcript"><div id="inner" class="chat-transcript-inner"></div></div></div><script src="/e.js"></script></body></html>` });
    }
    if (at === "/a.css") return route.fulfill({ contentType: "text/css", body: read("assets/css/fdai-console-shared.css") });
    if (at === "/e.js") return route.fulfill({ contentType: "application/javascript", body: ENGINE });
    return route.fulfill({ status: 404, body: "" });
  });
  await page.goto("https://console.example.com/");
  await page.evaluate((surface) => document.getElementById("inner").append(window.fdaiAgUiRenderer.renderDock([surface])), SURFACE);
  const sheets = page.locator(".ed-sheet");
  assert.equal(await sheets.count(), 2);
  const first = sheets.first();
  assert.equal(await first.locator("tbody tr").count(), 10);
  assert.equal(await first.locator("td b").count(), 0, "a cell is text and never markup");
  assert.match(await first.locator(".ed-sheet-head").textContent(), lang === "ko" ? /전체 4,200줄 가운데 앞의 130줄/ : /the first 130 of 4,200 rows/);
  assert.match(await sheets.nth(1).locator(".ed-sheet-head").textContent(), lang === "ko" ? /1줄/ : /1 row(?!s)/);
  await first.getByRole("button", { name: lang === "ko" ? /더 보기 \(120줄 남음\)/ : /Show more \(120 rows left\)/ }).click();
  await first.getByRole("button", { name: lang === "ko" ? /20줄 남음/ : /20 rows left/ }).click();
  assert.equal(await first.locator("tbody tr").count(), 130);
  assert.equal(await first.locator(".ed-sheet-btn:visible").count(), 1, "nothing more to show");
  await first.getByRole("button", { name: lang === "ko" ? "CSV 내려받기" : "Download CSV" }).click();
  assert.deepEqual(await page.evaluate(() => window.files), [[131, "day", "fdai-calculation-1.csv"]], "the file has the names of the columns and every row");
  assert.equal(await page.locator(".ed-sheet-program pre").isVisible(), false);
  await page.locator(".ed-sheet-program summary").click();
  assert.match(await page.locator(".ed-sheet-program pre").textContent(), /rowsOf/);
  if (lang === "en") assert.doesNotMatch(await page.locator(".ed-agui-card").textContent(), /[가-힣]/);
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), "only the table moves sideways");
  const card = await page.locator(".ed-agui-card").boundingBox();
  for (const button of await page.locator(".ed-sheet-btn:visible").all()) {
    const box = await button.boundingBox();
    assert.ok(box.x >= card.x && box.x + box.width <= card.x + card.width, "the button of the file is inside the card");
  }
  if (PICTURES) await page.screenshot({ path: path.join(PICTURES, `calculation-${lang}-${theme}-${width}.png`), fullPage: true });
  assert.deepEqual(errors, []);
  await page.close();
}

(async () => {
  const playwright = loadPlaywright();
  if (!playwright) throw new Error("Playwright is not installed");
  const browser = await playwright.chromium.launch();
  try {
    for (const view of [["ko", "light", 1200], ["en", "dark", 1200], ["en", "light", 390], ["ko", "dark", 390]]) await check(browser, view);
    console.log("passed: a calculation under an answer");
  } finally {
    await browser.close();
  }
})().catch((error) => { console.error(error); process.exit(1); });
