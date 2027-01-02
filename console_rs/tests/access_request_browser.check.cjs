// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check: somebody without the right to give a role asks the Owners for it, and an Owner finds the
// request behind the bell with the button that gives the role.
//
// Run: node console_rs/tests/access_request_browser.check.cjs [folder for pictures]
// Exit codes: 0 = every assertion passed, 1 = an assertion failed, 2 = needs-infrastructure.
const assert = require("node:assert/strict");
const path = require("node:path");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");

const SHOTS = process.argv[2] || "";
const gap = { key: "bbbb-2", path: "bbbb-2", change: "grant", reason: "asked", component: "core", name: "id-core", role: "Monitoring Reader", role_id: "r", scope: "/subscriptions/00000000-0000-0000-0000-000000000001", place: { ko: "구독 운영", en: "Subscription ops" }, effect: { ko: "메트릭을 읽지 못합니다.", en: "Metrics are not read." }, parts: [{ principal: "p" }], command: "az role assignment create" };
const now = Math.floor(Date.now() / 1000);

async function visit(browser, origin, { lang, width, owner, place = "/overview/dashboard" }) {
  const context = await browser.newContext({ viewport: { width, height: 900 } });
  await context.addInitScript((l) => localStorage.setItem("fdai-console-browser-prefs", JSON.stringify({ lang: l })), lang);
  const sent = [], errors = [];
  let open = owner;
  await context.route("**/api/v1/settings/access-gaps**", (r) => r.fulfill({ json: { missing: [gap], by_hand: [], removable: [], can_sign_in: true, may_change: owner, requests: open ? { [gap.key]: { by_name: "Kim", at_ms: now * 1000 } } : {} } }));
  await context.route("**/api/v1/settings/access-requests**", (r) => {
    sent.push([new URL(r.request().url()).pathname.split("/access-requests")[1], r.request().postDataJSON()]);
    open = !owner;
    return r.fulfill({ json: { requested: true, refused: true } });
  });
  await context.route(/\/api\/v1\/notifications\/inbox$/, (r) => r.fulfill({ json: {
    measurement_status: "measured", unread: 1, until: { approval: now }, counts: {}, rows_left: 0,
    rows: owner && open ? [{ kind: "approval", severity: "", unread: 1, count: 1, told_at: now - 60, mark: { key: "approval:1", from: 0, to: 0, until: now }, access: gap.key, label: { ko: "권한", en: "Permission" }, title: { ko: "권한 요청: Monitoring Reader", en: "Permission requested: Monitoring Reader" }, body: { ko: "Kim 님 · 구독 운영", en: "Kim · Subscription ops" }, href: "/settings/iam?tab=identities&right=bbbb-2" }] : [],
  } }));
  await context.route(/\/api\/v1\/notifications\/inbox\/read$/, (r) => r.fulfill({ json: { saved: true } }));
  const page = await context.newPage();
  page.setDefaultTimeout(15000);
  page.on("pageerror", (e) => errors.push(String(e)));
  await page.goto(origin + place);
  const shot = async (name) => { if (SHOTS) { await page.waitForTimeout(400); await page.screenshot({ path: path.join(SHOTS, `request-${name}-${lang}-${width}.png`) }); } };
  return { context, page, sent, errors, shot, drawer: page.locator("#fdaiDrawerPanel") };
}

const SCENARIOS = {
  async "a person without the right sends one request"(browser, origin) {
    for (const [lang, width] of [["ko", 1440], ["en", 390]]) {
      const on = await visit(browser, origin, { lang, width, owner: false, place: "/settings/iam?tab=identities&right=bbbb-2" });
      const button = on.drawer.getByRole("button", { name: lang === "ko" ? "소유자에게 요청" : "Ask an Owner" });
      await button.waitFor();
      await on.shot("ask");
      await button.click();
      await on.drawer.getByText(lang === "ko" ? "소유자에게 요청했습니다." : "The Owners have the request.", { exact: false }).waitFor();
      assert.deepEqual(on.sent, [["", { key: gap.key }]]);
      assert.equal(await button.count(), 0, "it is not sent twice");
      await on.shot("asked");
      assert.deepEqual(on.errors, []);
      await on.context.close();
    }
  },
  async "an owner opens the request from the bell, gives the role there or declines"(browser, origin) {
    for (const [lang, width] of [["ko", 1440], ["en", 390]]) {
      const t = (ko, en) => (lang === "ko" ? ko : en);
      const on = await visit(browser, origin, { lang, width, owner: true });
      await on.page.locator("#fdaiNotifCount").waitFor({ state: "visible" });
      await on.page.evaluate(() => window.fdaiNotifications.openModal());
      const row = on.page.locator('[data-inbox-key="approval:1"]').last();
      assert.match(await row.textContent(), t(/권한[\s\S]*Kim 님 · 구독 운영/, /Permission[\s\S]*Kim · Subscription ops/));
      await on.shot("bell");
      await row.click();
      await on.drawer.getByRole("button", { name: t("권한 주기", "Give the permission") }).waitFor();
      assert.match(await on.drawer.textContent(), t(/요청한 사람\s*Kim/, /Asked by\s*Kim/));
      await on.shot("owner");
      await on.drawer.getByRole("button", { name: t("요청 거절", "Decline the request") }).click();
      await on.page.waitForFunction(() => window.fdaiInbox.rows().length === 0);
      assert.deepEqual(on.sent, [["/refuse", { key: gap.key }]]);
      assert.deepEqual(on.errors, []);
      await on.context.close();
    }
  },
};

(async () => {
  const playwright = loadPlaywright();
  if (!playwright) process.exit(2);
  const server = await startServer({ runtimeAssets: true });
  const origin = `http://127.0.0.1:${server.address().port}`;
  const browser = await playwright.chromium.launch();
  let failed = 0;
  for (const [name, run] of Object.entries(SCENARIOS)) {
    await run(browser, origin).then(() => console.log(`ok   ${name}`), (e) => { failed += 1; console.log(`FAIL ${name}: ${e.stack}`); });
  }
  await browser.close();
  server.close();
  process.exit(failed ? 1 : 0);
})();
