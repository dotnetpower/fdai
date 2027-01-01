// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check: the link of a messenger answer opens exactly the missing permission that it names.
//
// Run: node console_rs/tests/missing_right_link_browser.check.cjs [folder for pictures]
// Exit codes: 0 = every assertion passed, 1 = an assertion failed, 2 = needs-infrastructure.
const assert = require("node:assert/strict");
const path = require("node:path");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");

const SHOTS = process.argv[2] || "";
const gap = (key, role) => ({ key, path: key, change: "grant", reason: "asked", component: "core", name: "id-core", role, role_id: key, scope: "/subscriptions/00000000-0000-0000-0000-000000000001", place: { ko: "구독 운영", en: "Subscription ops" }, effect: { ko: "메트릭을 읽습니다.", en: "Reads the metrics." }, parts: [{ principal: "p" }], command: "az role assignment create" });
const GAPS = { missing: [gap("aaaa-1", "Reader"), gap("bbbb-2", "Monitoring Reader")], by_hand: [], removable: [], can_sign_in: true, may_change: true };

async function opens(browser, origin, lang, key, width) {
  const context = await browser.newContext({ viewport: { width, height: 900 } });
  await context.addInitScript((l) => localStorage.setItem("fdai-console-browser-prefs", JSON.stringify({ lang: l })), lang);
  await context.route("**/api/v1/settings/access-gaps**", (r) => r.fulfill({ json: GAPS }));
  const page = await context.newPage();
  page.setDefaultTimeout(15000);
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  await page.goto(`${origin}/settings/iam?tab=identities&right=${key}`);
  if (key === "gone") await page.waitForSelector("#fdaiToast:not([hidden])");
  else {
    const title = `${lang === "ko" ? "부족한 권한" : "Missing permission"}: Monitoring Reader`;
    await page.waitForFunction((words) => [...document.querySelectorAll("h2, h3, [id$=DrawerTitle]")].some((n) => n.textContent.trim() === words && n.offsetParent), title);
    await page.getByText(lang === "ko" ? "권한 주기" : "Give the permission", { exact: true }).first().waitFor();
  }
  if (SHOTS) { await page.waitForTimeout(400); await page.screenshot({ path: path.join(SHOTS, `right-link-${lang}-${key}-${width}.png`) }); }
  assert.deepEqual(errors, []);
  await context.close();
}

(async () => {
  const playwright = loadPlaywright();
  if (!playwright) process.exit(2);
  const server = await startServer({ runtimeAssets: true });
  const origin = `http://127.0.0.1:${server.address().port}`;
  const browser = await playwright.chromium.launch();
  let failed = 0;
  for (const [lang, key, width] of [["ko", "bbbb-2", 1440], ["en", "bbbb-2", 390], ["ko", "gone", 1440]]) {
    await opens(browser, origin, lang, key, width).then(() => console.log(`ok   ${lang} ${key} ${width}`), (e) => { failed += 1; console.log(`FAIL ${lang} ${key} ${width}: ${e.message}`); });
  }
  await browser.close();
  server.close();
  process.exit(failed ? 1 : 0);
})();
