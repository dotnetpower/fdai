// Real-browser check for general, AI models, users and access, and integrations in the settings, for the
// people in the audit history, and for the pages outside the menu: sign-in and no access, and the error page. All answers are invented. A save
// goes only to an invented answer.
// Run: node console_rs/tests/settings_people_browser.check.cjs [name part]
// PICTURES=<folder> keeps a picture of every page outside the menu.
// Exit codes: 0 = pass, 1 = failure, 2 = needs infrastructure.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");
const { invented } = require("./lite_drawers_browser.check.cjs");

const guid = (n) => `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`;
const base = invented();
const DRAWER = "#fdaiPartsDrawer";
const template = (name) => fs.readFileSync(path.join(__dirname, "../templates", name), "utf8");

// `answers` maps "/path" or "POST /path" to a body, a function of the invented body and the sent data,
// or a failing status. A change without an answer is stopped.
async function open(browser, origin, url, answers = {}, options = {}) {
  const context = await browser.newContext({ viewport: { width: 1440, height: 1000 }, locale: "ko-KR", serviceWorkers: "block", ...options });
  const page = await context.newPage();
  page.setDefaultTimeout(12000);
  page.errors = [];
  page.changes = [];
  page.on("pageerror", (e) => page.errors.push(e.message));
  await context.route("**/api/**", async (route) => {
    const request = route.request();
    const { pathname } = new URL(request.url());
    const change = request.method() !== "GET";
    if (change) page.changes.push({ to: `${request.method()} ${pathname}`, sent: request.postDataJSON() });
    if (/\/stream|\/pulse$/.test(pathname)) return route.fulfill({ contentType: "text/event-stream", body: ": ready\n\n" });
    const own = answers[change ? `${request.method()} ${pathname}` : pathname];
    if (typeof own === "number") return route.fulfill({ status: own, contentType: "application/json", body: "{}" });
    if (change) return own ? route.fulfill({ contentType: "application/json", body: JSON.stringify(own) }) : route.abort();
    const answer = await base(request.url());
    const body = own === undefined ? answer.body : JSON.stringify(typeof own === "function" ? own(JSON.parse(String(answer.body))) : own);
    return route.fulfill({ status: own === undefined ? answer.status : 200, contentType: "application/json", body }).catch(() => {});
  });
  await page.goto(origin + url);
  return page;
}
const drawerText = async (page) => {
  await page.waitForSelector(DRAWER);
  return `${await page.locator("#fdaiDrawerTitle").innerText()}\n${await page.locator(DRAWER).innerText()}`;
};
/** A save that changes access asks once more. Nothing leaves before the answer. */
const confirm = async (page) => {
  const box = page.locator(".sl-action-confirm");
  await box.waitFor();
  assert.deepEqual(page.changes, []);
  await box.locator("button").first().click();
};
const IAM = "/api/v1/settings/iam";
/** The invented answer as an Owner sees it. */
const asOwner = (more = {}) => (b) => {
  const d = b.data;
  Object.assign(d.self.principal, { role: "Owner", roles: ["Owner"] });
  d.session_principals.forEach((s) => Object.assign(s, { role: "Owner", roles: ["Owner"] }));
  d.iam.access_authority = { ...d.iam.access_authority, is_owner: true, can_manage_group_membership: true };
  d.iam.principal.roles = ["Owner"];
  return { ...b, data: { ...d, ...(typeof more === "function" ? more() : more) } };
};
const request = (n) => ({ request_id: `req-${n}`, requested_role: "Reader", target_subject_id: guid(n), requester_subject_id: guid(n), target_username: `person${n}@example.com`, created_at: "2026-12-16T00:05:12Z", reason: "운영 현황을 봐야 합니다", scope: "subscription", status: "pending" });
const noOverflow = (page) => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth);

const ACCESS = {
  unauth: [{ authenticated: false }, "FDAI 로그인", "Sign in to FDAI"],
  none: [{}, "권한 신청", "Request access"],
  pending: [{ status: "pending" }, "관리자가 확인하는 중", null],
  approved: [{ status: "approved" }, "승인 완료", null],
  rejected: [{ status: "rejected", reviewer_note: "팀을 적어 주세요" }, "권한 다시 신청", null],
};
/** Shows one page outside the shell, with the assets of the checkout. */
async function alone(browser, html, { lang = "ko", width = 1280, theme = "dark", answers = {}, name } = {}) {
  const context = await browser.newContext({ viewport: { width, height: 844 }, colorScheme: theme });
  await context.addInitScript(([l, t]) => { localStorage.setItem("fdai_v1_lang", l); localStorage.setItem("fdai_v1_theme", t); }, [lang, theme]);
  const page = await context.newPage();
  page.setDefaultTimeout(12000);
  page.errors = [];
  page.changes = [];
  page.on("pageerror", (e) => page.errors.push(e.message));
  await context.route("**/*", (route) => {
    const r = route.request();
    const { pathname } = new URL(r.url());
    if (r.method() !== "GET") page.changes.push({ to: `${r.method()} ${pathname}`, sent: r.postDataJSON() });
    if (pathname === "/no/such/page") return route.fulfill({ contentType: "text/html", body: html });
    const own = answers[`${r.method()} ${pathname}`];
    if (own) return route.fulfill({ contentType: "application/json", body: JSON.stringify(own) });
    const file = path.join(__dirname, "../assets", pathname);
    return fs.existsSync(file) ? route.fulfill({ path: file }) : route.fulfill({ status: 404, body: "" });
  });
  await page.goto(`http://console.test/no/such/page?lang=${lang}&theme=${theme}`);
  if (process.env.PICTURES && name) await page.screenshot({ path: path.join(process.env.PICTURES, `${name}-${lang}-${width}-${theme}.png`) });
  return page;
}
const accessPage = (state, more = {}) => {
  const { authenticated = true, ...request } = ACCESS[state][0];
  const self = { enforcement_active: true, can_access_console: false, persistence_available: true, authenticated, ...more };
  if (authenticated) self.principal = { subject_id: guid(1), username: "operator@example.com", roles: [] };
  if (request.status) self.request = { request_id: "req-iam-self-1", created_at: "2026-12-16T00:05:12Z", ...request };
  return template("access_required.html")
    .replace("/*FDAI_ACCESS_STYLE*/", () => template("access_required.css"))
    .replace("<!--FDAI_ACCESS_BOOTSTRAP-->", () => `<script>window.__FDAI_ACCESS_SELF__=${JSON.stringify(self)}</script>`);
};
const errorPage = (kind) => template("error_page.html").replace("/*FDAI_ERROR_KIND*/", kind);
const LOOKS = [{ lang: "ko", width: 1280, theme: "light" }, { lang: "en", width: 390, theme: "dark" }];

const SCENARIOS = {
  async "a failed read says so on every screen and works again on retry"(browser, origin) {
    const cases = [
      ["models", "/api/v1/settings/models", "#slModelsCatalogBody", "#slModelsCatalogBody [data-sl-item-id]"],
      ["iam", IAM, "#slIamUserTable", "#slIamUserTbody [data-sl-item-id]"],
      ["integrations", "/api/v1/settings/integrations", "#slIntStatusList", "#slIntStatusList .fp-row"],
      ["integrations?tab=delivery", "/api/v1/operations/conversation-delivery", "#slDelivRatioBars", "#slDelivRatioBars .fp-row"],
    ];
    await Promise.all(cases.map(async ([screen, api, box, row]) => {
      const answers = { [api]: 503 };
      const page = await open(browser, origin, `/settings/${screen}`, answers);
      const retry = page.locator(`${box} .fp-state button`).first();
      await retry.waitFor().catch(() => assert.fail(`${screen}: no retry in ${box}`));
      assert.equal(await page.locator(row).count(), 0, `${api}: no rows after a failure`);
      delete answers[api];
      await retry.click();
      await page.locator(row).first().waitFor();
      assert.deepEqual(page.errors, []);
      await page.context().close();
    }));
  },

  async "general settings stay usable when the account cannot be read"(browser, origin) {
    const page = await open(browser, origin, "/settings/general", { "/api/v1/settings/general": 503 });
    await page.locator("#slGeneralStatusBadge").waitFor();
    assert.match(await page.locator("#slGeneralStatusBadge").innerText(), /불러오지 못했습니다/);
    assert.ok(await page.locator("#slLocaleSelect").isVisible());
    assert.deepEqual(page.errors, []);
  },

  async "a changed answer setting is saved once, and a refused one says so"(browser, origin) {
    const SAVE = "PATCH /api/v1/settings/general";
    const answers = { [SAVE]: { persisted: true } };
    const page = await open(browser, origin, "/settings/general", answers);
    await page.waitForFunction(() => document.getElementById("slAnswerDetail")?.value === "standard");
    await page.waitForTimeout(500);
    await page.selectOption("#slAnswerDetail", "concise");
    await page.waitForFunction(() => /저장됨/.test(document.getElementById("slGeneralAutoSaveState").innerText));
    assert.deepEqual(page.changes.map((c) => [c.to, c.sent.answer_detail]), [[SAVE, "concise"]]);
    answers[SAVE] = 503;
    await page.selectOption("#slAnswerFormat", { index: 1 });
    await page.waitForFunction(() => /실패/.test(document.getElementById("slGeneralAutoSaveState").innerText));
    assert.deepEqual(page.errors, []);
  },

  async "two hundred people are searched, filtered and opened"(browser, origin) {
    const managed_users = Array.from({ length: 200 }, (_, i) => ({ subject_id: guid(i + 100), display_name: `사용자 ${i + 1}`, role: i % 10 ? "Reader" : "Approver", scope: "subscription", principal_kind: "user" }));
    const page = await open(browser, origin, "/settings/iam", { [IAM]: asOwner({ managed_users, managed_users_count: 200 }) });
    const rows = page.locator("#slIamUserTbody tr[data-sl-item-id]:visible");
    await rows.first().waitFor();
    await page.fill("#slIamUserSearch", "사용자 200");
    await page.waitForFunction(() => [...document.querySelectorAll("#slIamUserTbody tr[data-sl-item-id]")].filter((r) => r.offsetParent).length === 1);
    await rows.first().click();
    const text = await drawerText(page);
    assert.match(text, /사용자 200/);
    assert.match(text, /조회자/);
    assert.doesNotMatch(text, /undefined|NaN|\[object|null/);
    await page.keyboard.press("Escape");
    await page.click("#slIamUserResetBtn");
    await page.selectOption("#slIamRoleFilter", "Approver");
    await page.waitForFunction(() => [...document.querySelectorAll("#slIamUserTbody tr[data-sl-item-id]")].filter((r) => r.offsetParent).every((r) => r.dataset.iamRole === "Approver"));
    assert.ok(await rows.count() > 0);
    assert.ok(await noOverflow(page));
    assert.deepEqual([page.errors, page.changes], [[], []]);
  },

  async "a role is given to a person, and the reason is optional"(browser, origin) {
    const SAVE = `POST ${IAM}/users`;
    const page = await open(browser, origin, "/settings/iam", { [IAM]: asOwner(), [SAVE]: { persisted: true } });
    await page.locator("#slIamUserTbody [data-sl-item-id]").first().waitFor();
    await page.click("#slIamToggleAssignUserBtn");
    await page.click("#slIamAssignUserBtn");
    assert.match(await page.locator("#slIamAssignUserFeedback").innerText(), /이메일/);
    assert.deepEqual(page.changes, []);
    await page.fill("#slIamUserSubject", "new.person@example.com");
    await page.click("#slIamAssignUserBtn");
    assert.match(await page.locator(".sl-action-confirm").innerText(), /new\.person@example\.com에게 조회자 역할을/);
    await confirm(page);
    await page.waitForFunction(() => document.getElementById("slIamAssignUserCard").hidden);
    assert.deepEqual(page.changes.map((c) => [c.to, c.sent.subject_id, c.sent.role, c.sent.justification]), [[SAVE, "new.person@example.com", "Reader", ""]]);
    assert.deepEqual(page.errors, []);
  },

  async "an access request is decided without a reason, and my own is not mine to decide"(browser, origin) {
    const SAVE = `POST ${IAM}/decisions`;
    let left = [1, 2, 3];
    const page = await open(browser, origin, "/settings/iam", {
      [IAM]: asOwner(() => ({ pending_requests: left.map((n) => ({ ...request(n), self_owned: n === 3 })) })),
      [SAVE]: { persisted: true },
    });
    await page.click('[data-iam-subtab="iam-requests"]');
    const cards = page.locator("#slIamInboxList [data-iam-req]");
    await cards.nth(2).waitFor();
    assert.equal(await cards.nth(2).locator("[data-iam-decide]").count(), 0);
    const approve = cards.first().locator('[data-iam-decide="approve"]');
    assert.match(await cards.first().innerText(), /운영 현황을 봐야 합니다/);
    left = [2, 3];
    await approve.click();
    await confirm(page);
    await page.waitForFunction(() => document.querySelectorAll("#slIamInboxList [data-iam-req]").length === 2);
    assert.deepEqual(page.changes.map((c) => [c.to, c.sent.request_id, c.sent.decision, c.sent.reason]), [[SAVE, "req-1", "approve", ""]]);
    assert.deepEqual(page.errors, []);
  },

  async "people in requests have names, also when the record holds only an account ID"(browser, origin) {
    const byId = (n, more) => ({ ...request(n), target_username: "", reason: "", ...more });
    const page = await open(browser, origin, "/settings/iam", {
      [IAM]: asOwner({
        managed_users: [{ subject_id: guid(2), display_name: "박운영", role: "Reader", scope: "subscription", principal_kind: "user", assigned_by: guid(9), assigned_by_name: "이소유" }],
        pending_requests: [byId(1, { target_name: "김운영", target_username: "kim@example.com" }), byId(2), byId(3, { target_subject_id: guid(2) }), byId(4)],
        recorded_decisions: [{ key: "k", recorded_at: "2026-12-16T00:05:12Z", decision: { request_id: "req-8", decision: "reject", reason: "", target_subject_id: guid(2), actor_subject_id: guid(9) } }],
      }),
    });
    await page.click('[data-iam-subtab="iam-requests"]');
    const cards = page.locator("#slIamInboxList [data-iam-req]");
    await cards.nth(3).waitFor();
    assert.deepEqual(await cards.locator(".sl-iam-req-subject").allInnerTexts(), ["김운영", "박운영", "박운영", "이름을 모르는 계정 (00000000…0004)"]);
    assert.match(await cards.first().innerText(), /kim@example\.com · 본인이 요청/);
    assert.match(await cards.nth(2).innerText(), /요청한 사람 이름을 모르는 계정/);
    assert.match(await page.locator("#slIamHistoryList").innerText(), /박운영[\s\S]*검토한 사람 이소유/);
    assert.doesNotMatch(await page.locator("#slIamPanel-requests").innerText(), /[0-9a-f]{8}-[0-9a-f]{4}-/);
    if (process.env.PICTURES) await page.waitForTimeout(400).then(() => page.screenshot({ path: path.join(process.env.PICTURES, "iam-requests.png") }));
    await cards.first().locator(".sl-iam-req-subject").click();
    assert.match(await drawerText(page), /김운영[\s\S]*요청 이유를 적지 않았습니다[\s\S]*kim@example\.com/);
    assert.deepEqual([page.errors, page.changes], [[], []]);
  },

  async "access is requested without a reason, for myself or by a typed account"(browser, origin) {
    const SEND = `POST ${IAM}/requests`;
    const page = await open(browser, origin, "/settings/iam", { [IAM]: (b) => { const own = asOwner()(b); Object.assign(own.data.self.principal, { subject_id: guid(7), username: "me@example.com" }); return own; }, [SEND]: { persisted: true } });
    await page.click('[data-iam-subtab="iam-requests"]');
    await page.locator("#slIamInboxList .fp-state, #slIamInboxList [data-iam-req]").first().waitFor();
    await page.click("#slIamToggleNewReqBtn");
    assert.equal(await page.inputValue("#slIamReqRequester"), "me@example.com");
    if (process.env.PICTURES) await page.screenshot({ path: path.join(process.env.PICTURES, "iam-new-request.png") });
    await page.fill("#slIamReqRequester", "");
    await page.click("#slIamReqSubmitBtn");
    await confirm(page);
    await page.waitForFunction(() => document.getElementById("slIamNewReqCard").hidden);
    assert.deepEqual(page.changes.map((c) => [c.to, c.sent.requester_subject_id, c.sent.target_subject_id, c.sent.reason]), [[SEND, guid(7), guid(7), ""]]);
    assert.deepEqual(page.errors, []);
  },

  async "a role is removed by name and without a reason"(browser, origin) {
    const SAVE = `POST ${IAM}/users/revoke`;
    const managed_users = [{ subject_id: guid(2), display_name: "박운영", role: "Reader", scope: "subscription", principal_kind: "user" }];
    const page = await open(browser, origin, "/settings/iam", { [IAM]: asOwner({ managed_users }), [SAVE]: { persisted: true } });
    await page.locator(`[data-iam-revoke-user="${guid(2)}"]`).click();
    assert.equal(await page.inputValue("#slIamRevokeUserSubject"), "박운영");
    await page.click("#slIamConfirmRevokeUserBtn");
    await page.waitForFunction(() => document.getElementById("slIamRevokeUserCard").hidden);
    assert.deepEqual(page.changes.map((c) => [c.to, c.sent.subject_id, c.sent.reason]), [[SAVE, guid(2), ""]]);
    assert.deepEqual(page.errors, []);
  },

  async "a link opens the right tab and item, and the tab stays"(browser, origin) {
    const page = await open(browser, origin, "/settings/integrations?tab=delivery&item=integration:delivery:teams");
    assert.match(await drawerText(page), /Teams/);
    await page.keyboard.press("Escape");
    assert.ok(await page.locator("#slIntPanel-delivery").isVisible());
    for (const tab of ["channels", "mail", "intake", "delivery", "status"]) {
      await page.click(`[data-int-tab="${tab}"]`);
      assert.ok(await page.locator(`#slIntPanel-${tab}`).isVisible(), tab);
      assert.equal(await page.locator("[data-int-tab-panel]:visible").count(), 1, tab);
    }
    assert.deepEqual([page.errors, page.changes], [[], []]);
  },

  async "a pinned detail leaves every screen readable at 1120 pixels"(browser, origin) {
    const cases = [
      ["general", null],
      ["models", "#slModelsCatalogBody [data-sl-item-id]"],
      ["iam", "#slIamUserTbody [data-sl-item-id]"],
      ["integrations", "#slIntStatusList .fp-row"],
    ];
    await Promise.all(cases.map(async ([screen, row]) => {
      const page = await open(browser, origin, `/settings/${screen}`);
      if (row) {
        await page.locator(row).first().click();
        await page.waitForSelector(DRAWER);
        await page.click("#fdaiDrawerPin");
      }
      await page.setViewportSize({ width: 1120, height: 900 });
      await page.waitForTimeout(700);
      if (process.env.PICTURES) await page.screenshot({ path: path.join(process.env.PICTURES, `pinned-${screen}.png`) });
      // Nothing reaches past its own card, except inside a box that scrolls.
      const cut = await page.evaluate(() => {
        const panel = document.querySelector(".panel-view:not([hidden])");
        const scrolls = (e) => { for (let p = e.parentElement; p && p !== panel; p = p.parentElement) if (/auto|scroll|hidden|clip/.test(getComputedStyle(p).overflowX)) return true; return false; };
        const edge = panel.getBoundingClientRect().right + 1;
        return [...panel.querySelectorAll("*")].filter((e) => e.offsetParent && e.getBoundingClientRect().right > edge && !scrolls(e)).slice(0, 5).map((e) => `${e.tagName}#${e.id}.${e.className}`);
      });
      assert.deepEqual(cut, [], screen);
      assert.ok(await noOverflow(page), screen);
      assert.deepEqual(page.errors, []);
      await page.context().close();
    }));
  },

  async "an approver sees the operating policy but cannot change it, and an owner can"(browser, origin) {
    const POLICY = "/api/v1/settings/runtime";
    const SAVE = `PATCH ${POLICY}`;
    const as = (can_manage) => ({ [POLICY]: { measurement_status: "measured", measurement_state: "measured", db_writes_allowed: true, can_manage, data: { revision: 3, autonomy_profile: "multi-operator-shadow", approval_expiry_min: 4320, turn_budget_sec: 60, batch_concurrency: 1, availability_policy: { enabled: true } } }, [SAVE]: { persisted: true } });
    const page = await open(browser, origin, "/settings/runtime", as(false));
    const note = page.locator("#slRuntimeOwnerOnly");
    await note.waitFor();
    assert.match(await note.innerText(), /소유자만/);
    const controls = page.locator('[data-sl-form-panel="settings-runtime"] :is([data-sl-control], [data-sl-switch])');
    assert.equal(await controls.count(), 7);
    for (const control of await controls.all()) assert.ok(await control.isDisabled());
    assert.deepEqual([page.errors, page.changes], [[], []]);

    const owner = await open(browser, origin, "/settings/runtime", as(true));
    await owner.waitForFunction(() => /마지막 저장/.test(document.getElementById("slRuntimeRevBadge").innerText));
    assert.ok(!(await owner.locator("#slRuntimeOwnerOnly").isVisible()));
    await owner.fill("#slTurnBudget", "61");
    await owner.locator("#slTurnBudget").blur();
    for (let i = 0; i < 40 && !owner.changes.length; i += 1) await owner.waitForTimeout(100);
    assert.deepEqual(owner.changes.map((c) => [c.to, c.sent.turn_budget_sec]), [[SAVE, 61]]);
    assert.deepEqual(owner.errors, []);

    const spender = await open(browser, origin, "/settings/runtime", as(true));
    await spender.waitForFunction(() => /마지막 저장/.test(document.getElementById("slRuntimeRevBadge").innerText));
    await spender.fill("#slCostAlertMin", "-1");
    await spender.waitForFunction(() => /0 이상의 정수/.test(document.getElementById("slCostAlertMinHint").innerText));
    await spender.fill("#slCostAlertMin", "5");
    await spender.locator("#slCostAlertMin").blur();
    for (let i = 0; i < 40 && !spender.changes.length; i += 1) await spender.waitForTimeout(100);
    assert.deepEqual(spender.changes.map((c) => [c.to, c.sent.cost_alert_min]), [[SAVE, 5]]);
    assert.deepEqual(spender.errors, []);
  },

  async "the sign-in page says what to do in every state"(browser) {
    await Promise.all(Object.entries(ACCESS).flatMap(([state, [, ko, en]]) => LOOKS.map(async (look) => {
      const page = await alone(browser, accessPage(state), { ...look, name: `access-${state}` });
      const text = await page.locator("body").innerText();
      const title = look.lang === "ko" ? ko : en;
      if (title) assert.ok(text.includes(title), `${state}: ${text.slice(0, 200)}`);
      assert.doesNotMatch(text, /undefined|NaN|\[object|null/);
      if (look.lang === "en") assert.doesNotMatch(text.replace(/팀을 적어 주세요/, ""), /[가-힣]/);
      if (look.lang === "ko") assert.ok(state !== "rejected" || text.includes("팀을 적어 주세요"));
      assert.ok(await noOverflow(page), state);
      // Everything can be reached by scrolling, also on a phone.
      const last = page.locator(state === "unauth" ? "#arSignInLink" : "#arSignOutLink");
      await last.scrollIntoViewIfNeeded();
      const box = await last.boundingBox();
      assert.ok(box && box.y >= 0 && box.y + box.height <= 844, `${state}: the last button is out of reach`);
      assert.deepEqual(page.errors, []);
      await page.context().close();
    })));
  },

  async "the audit history shows people by name, and an unknown account as one"(browser, origin) {
    const known = guid(91), unknown = guid(92);
    const people = (b) => {
      const [first = {}, second = {}, third = {}] = b.data.items;
      const at = (item, more) => Object.assign(item, { actor_role: "담당자", agent_icon: "/agent-icons/var.svg", action_kind: "operator.note", action_label_ko: "운영 기록", entry: {} }, more);
      at(first, { actor: known, actor_name: "김운영", actor_label: "김운영" });
      at(second, { actor: unknown, actor_label: "담당자" });
      Object.assign(third, { actor: "Var", actor_label: "Var", action_kind: "hil.approved", entry: { approver: known, approver_name: "김운영", requested_by: unknown } });
      b.data.summary.actors.push({ actor: known, actor_name: "김운영", actor_label: "김운영", role: "담당자", count: 3 }, { actor: "var.kim@example.com", actor_label: "담당자", role: "담당자", count: 1 });
      return b;
    };
    const page = await open(browser, origin, "/evidence/audit", { "/api/v1/evidence/audit": people });
    const main = page.locator("main");
    const row = main.locator("text=조치 승인 >> visible=true").first();
    await row.waitFor();
    const unknownText = `이름을 모르는 계정 (${unknown.slice(0, 8)}…)`;
    const text = await main.innerText();
    assert.ok(text.includes(unknownText), text.slice(0, 400));
    assert.ok(!text.includes(known) && !text.includes(unknown));
    // The filter offers each person by name, and an email is never read as the agent in it.
    const choices = await page.locator("#evAuditAgent option").evaluateAll((all) => all.map((o) => [o.value, o.textContent]));
    assert.deepEqual(choices.filter(([value]) => value === known || value.includes("@")), [[known, "김운영"], ["var.kim@example.com", "var.kim@example.com"]]);
    await row.click();
    const drawer = page.locator("[role=dialog]").filter({ hasText: "결정한 사람" }).first();
    await drawer.waitFor();
    const shown = await drawer.innerText();
    assert.match(shown, /결정한 사람\s+김운영/);
    assert.ok(shown.includes(unknownText) && shown.includes("김운영 님이"), shown);
    if (process.env.PICTURES) {
      await page.waitForTimeout(600);
      await page.screenshot({ path: path.join(process.env.PICTURES, "audit-people.png") });
    }
    assert.deepEqual([page.errors, page.changes], [[], []]);
  },

  async "a model that is in Azure is found, checked and registered"(browser, origin) {
    const found = { measurement_status: "measured", notices: [], deployments: [
      { deployment: { deployment_name: "old-one", family: "gpt-5-mini", publisher: "OpenAI", tier: "T1" }, account: "ai-one", registered: true, roles: ["t1.narrator"] },
      { deployment: { deployment_name: "embed", family: "text-embedding-3-small", publisher: "OpenAI", tier: "T1-embedding" }, account: "ai-one", registered: false, roles: ["t1.embedding"] },
      { deployment: { deployment_name: "chat-two", family: "gpt-6-luna", publisher: "OpenAI", tier: "T1" }, account: "ai-two", registered: false, roles: ["t1.narrator", "t1.judge"] },
    ] };
    const page = await open(browser, origin, "/settings/models", { "/api/v1/settings/models/azure-deployments": found, "POST /api/v1/settings/models/deployments": { persisted: true, chat_connected: true, answered: true } });
    await page.locator("#slModelRegisterGroup > summary").click();
    await page.waitForFunction(() => document.querySelectorAll("#slModelAddPick option").length === 3);
    assert.equal(await page.locator("#slModelAddRole").inputValue(), "t1.embedding"); // the first that is not registered
    await page.selectOption("#slModelAddPick", { label: "chat-two (gpt-6-luna) · ai-two" });
    assert.equal(await page.locator("#slModelAddRole").inputValue(), "t1.narrator");
    if (process.env.PICTURES) await page.locator("#slModelRegisterGroup").screenshot({ path: path.join(process.env.PICTURES, "model-register.png") });
    await page.click("#slModelAddBtn");
    await confirm(page);
    await page.waitForFunction(() => /채팅에 연결했습니다/.test(document.getElementById("slModelAddFeedback").textContent));
    assert.equal(page.changes.length, 1);
    const { sent } = page.changes[0];
    assert.deepEqual([sent.account, sent.deployment_name, sent.capability_role, sent.endpoint], ["ai-two", "chat-two", "t1.narrator", undefined]);
    assert.deepEqual(page.errors, []);
  },

  async "a missing right on the models shows the command for the administrator"(browser, origin) {
    const denied = { code: "azure_read_denied", message_ko: "콘솔이 Azure AI 계정을 읽을 권한이 없습니다.", message_en: "The console may not read the Azure AI account.", grant_command: "az role assignment create --assignee x" };
    const page = await open(browser, origin, "/settings/models", { "/api/v1/settings/models/azure-deployments": { measurement_status: "not-measured", notices: [denied], deployments: [] }, "POST /api/v1/settings/models/deployments": { persisted: true } });
    await page.locator("#slModelRegisterGroup > summary").click();
    await page.locator("#slRegisterNote code").waitFor();
    assert.match(await page.locator("#slRegisterNote").innerText(), /읽을 권한이 없습니다[\s\S]*az role assignment create/);
    assert.equal(await page.locator("#slRegisterNote button").getAttribute("data-copy-value"), denied.grant_command);
    // Without a chosen model nothing is asked and nothing is sent.
    await page.click("#slModelAddBtn");
    assert.match(await page.locator("#slModelAddFeedback").innerText(), /모델을 고르세요/);
    // The address can be entered instead.
    await page.locator("#slModelAddDirect > summary").click();
    await page.fill("#slModelAddEndpoint", "https://other.openai.azure.com");
    await page.fill("#slModelAddDeploymentName", "mine");
    await page.click("#slModelAddBtn");
    await confirm(page);
    await page.waitForFunction(() => /등록했습니다/.test(document.getElementById("slModelAddFeedback").textContent));
    assert.deepEqual([page.changes[0].sent.endpoint, page.changes[0].sent.deployment_name, page.changes[0].sent.capability_role], ["https://other.openai.azure.com", "mine", "t1.narrator"]);
    assert.deepEqual(page.errors, []);
  },

  async "a chosen model that deep analysis does not use is named, with what helps"(browser, origin) {
    const [analysis, check] = ["OpenAI:o3", "xAI:grok-4"];
    let unused = { t2_secondary: "not_registered" };
    const page = await open(browser, origin, "/settings/models", {
      "/api/v1/settings/models": (b) => {
        b.data.saved_preferences.values = { t2_primary: analysis, t2_secondary: check };
        b.data.t2_model_policy.unused_choices = unused;
        return b;
      },
    });
    const says = (text) => page.waitForFunction((t) => document.getElementById("slT2PairStatus")?.textContent.includes(t), text);
    await says("고른 검증 모델은 아직 실제 분석에 쓰이지 않습니다");
    assert.match(await page.locator("#slT2PairStatus").innerText(), /등록하세요/);
    unused = { t2_primary: "call_form", t2_secondary: "call_form" };
    await page.reload();
    await says("분석 모델, 검증 모델은 아직");
    unused = {};
    await page.reload();
    await says("다음 분석부터 씁니다");
    assert.deepEqual(page.errors, []);
  },

  async "one chat model is planned, created and explained when Azure refuses"(browser, origin) {
    const spec = { deployment_name: "fdai-t1-gpt-6-luna", publisher: "OpenAI", family: "gpt-6-luna", tier: "T1", version: "1", sku_name: "GlobalStandard", capacity_tpm: 50000 };
    const item = { ...spec, status: "failed", reason_code: "permission_denied", message: "403" };
    const job = { job_id: "job-1", status: "running", total_count: 1, succeeded_count: 0, items: [{ ...item, status: "pending", reason_code: null }] };
    const page = await open(browser, origin, "/settings/models", {
      "/api/v1/settings/models": (b) => ({ ...b, data: { ...b.data, deployed: true } }),
      "POST /api/v1/settings/models/provision/plan": { account: { name: "ai-one", location: "koreacentral" }, specs: [spec], summary: { total_count: 1, t1_count: 1, t2_count: 0, total_capacity_tpm: 50000 }, warnings: [{ ko: "알려 둘 점", en: "A note" }] },
      "POST /api/v1/settings/models/provision/apply": { job },
      "/api/v1/settings/models/provision/jobs": { jobs: [{ ...job, status: "failed", grant_command: "az role assignment create --role y", items: [item] }] },
    });
    await page.waitForSelector("#slModelsCatalogBody [data-sl-item-id]");
    await page.locator("#slArmProvisionGroup > summary").click();
    assert.ok(!(await page.locator("#slArmAuthMode").isVisible()), "a deployed console has one identity");
    await page.click("#slProvisionChatBtn");
    await page.waitForSelector("#slProvisionPlanTbody tr");
    assert.equal(page.changes[0].sent.tier_scope, "chat_one");
    assert.equal(await page.locator("#slProvisionPlanWarnings").innerText(), "알려 둘 점");
    await page.click("#slProvisionApplyBtn");
    assert.equal(page.changes.length, 1, "nothing is created before the second press");
    await page.click("#slProvisionApplyBtn");
    await page.waitForFunction(() => /만들 권한이 없습니다/.test(document.getElementById("slProvisionJobTbody").textContent));
    assert.match(await page.locator("#slProvisionJobNote").innerText(), /az role assignment create --role y/);
    if (process.env.PICTURES) await page.locator("#slArmProvisionGroup").screenshot({ path: path.join(process.env.PICTURES, "model-create.png") });
    assert.deepEqual(page.errors, []);
  },

  async "no request form without a store to keep the request"(browser) {
    const page = await alone(browser, accessPage("none", { persistence_available: false }));
    assert.ok(await page.locator("#arClosedNote").isVisible());
    assert.ok(!(await page.locator("#arRequestForm").isVisible()));
    assert.deepEqual([page.errors, page.changes], [[], []]);
  },

  async "the error page names the problem and the way out"(browser) {
    const titles = { "not-found": ["없는 페이지", "Page not found"], "menu-off": ["쓸 수 없는 메뉴", "Menu not available"], failed: ["페이지를 열지 못했습니다", "The page did not open"] };
    await Promise.all(Object.entries(titles).flatMap(([kind, title]) => LOOKS.map(async (look) => {
      const page = await alone(browser, errorPage(kind), { ...look, name: `error-${kind}` });
      assert.equal(await page.locator("h1").innerText(), title[look.lang === "ko" ? 0 : 1]);
      assert.equal(await page.locator("#address").innerText(), "/no/such/page");
      assert.equal(await page.locator("#retry").isVisible(), kind === "failed");
      assert.equal(await page.locator("#home").getAttribute("href"), "/");
      if (look.lang === "en") assert.doesNotMatch(await page.locator("body").innerText(), /[가-힣]/);
      assert.ok(await noOverflow(page));
      assert.deepEqual(page.errors, []);
      await page.context().close();
    })));
  },
};

(async () => {
  const pw = loadPlaywright();
  if (!pw) {
    console.log("needs infrastructure: playwright is not installed");
    process.exit(2);
  }
  const server = await startServer({ runtimeAssets: true });
  const origin = `http://127.0.0.1:${server.address().port}`;
  const browser = await pw.chromium.launch();
  let failed = 0;
  const only = process.argv[2] || "";
  await Promise.all(Object.entries(SCENARIOS).filter(([name]) => name.includes(only)).map(async ([name, run]) => {
    try {
      await run(browser, origin);
      console.log(`ok - ${name}`);
    } catch (error) {
      failed += 1;
      console.log(`not ok - ${name}\n    ${String(error.message).split("\n").slice(0, 14).join("\n    ")}`);
    }
  }));
  await browser.close();
  server.closeAllConnections();
  server.close();
  process.exit(failed ? 1 : 0);
})();
