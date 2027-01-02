// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check for general, AI models, users and access, and integrations in the settings, for the
// people in the audit history, and for the pages outside the menu: sign-in and no access, and the error page. All answers are invented. A save
// goes only to an invented answer.
// Run: node console_rs/tests/settings_people_browser.check.cjs [name part]
// PICTURES=<folder> keeps a picture of every page outside the menu.
// Exit codes: 0 = pass, 1 = failure, 2 = needs infrastructure.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { fewAtOnce, loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");
const { invented } = require("./lite_drawers_browser.check.cjs");

const guid = (n) => `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`;
const base = invented();
const FIXTURES = { lite: require("./lite_drawers.fixtures.json"), roundTwo: require("./round_two_drawers.fixtures.json") };
const DRAWER = "#fdaiPartsDrawer";
const template = (name) => fs.readFileSync(path.join(__dirname, "../templates", name), "utf8");

// `answers` maps "/path" or "POST /path" to a body, a function of the invented body and the sent data,
// a failing status, or [status, body]. A change without an answer is stopped.
// `wait` holds every read until the promise is done.
async function open(browser, origin, url, answers = {}, { wait, ...options } = {}) {
  const context = await browser.newContext({ viewport: { width: 1440, height: 1000 }, locale: "ko-KR", serviceWorkers: "block", ...options });
  const page = await context.newPage();
  page.setDefaultTimeout(12000);
  page.setDefaultNavigationTimeout(45000);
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
    if (Array.isArray(own)) return route.fulfill({ status: own[0], contentType: "application/json", body: JSON.stringify(own[1]) });
    if (change) return own ? route.fulfill({ contentType: "application/json", body: JSON.stringify(own) }) : route.abort();
    await wait;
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
const DIRECTORY = `${IAM}/directory`;
const found = (n, name, email, more = {}) => ({ id: guid(n), name, email, sign_in_name: `u${n}@example.com`, kind: "user", guest: false, source: "directory", recorded_as: "", ...more });
/** Two people with the same name, one of them a guest, and a group. */
const directory = () => ({
  items: [found(21, "김민수", "minsu.kim@example.com"), found(22, "김민수", "minsu2@partner.example", { guest: true }), found(23, "운영팀", "ops@example.com", { kind: "group", sign_in_name: "" })],
  more: false, people: "ok", groups: "ok",
});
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
  page.setDefaultNavigationTimeout(45000);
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

  async "the list says what a saved role does, and nobody changes the own role"(browser, origin) {
    let me;
    const people = [["a", "Reader", {}], ["b", "Approver", { effective: false }], ["c", "Reader", { effective: false, principal_kind: "group" }], ["d", "Reader", { effective: false, scope: "rg-example" }]];
    const answer = (b) => asOwner(() => {
      me = b.data.self.principal;
      return { managed_users: [{ subject_id: me.subject_id, display_name: "나", role: "Reader", scope: "subscription", principal_kind: "user", effective: false },
        ...people.map(([id, role, more]) => ({ subject_id: `person-${id}`, display_name: `사용자 ${id}`, role, scope: "subscription", principal_kind: "user", effective: true, ...more }))] };
    })(b);
    for (const [locale, notes, own] of [
      ["ko-KR", ["최대 이 역할까지 사용", "역할을 다시 저장하면 적용됩니다", "그룹의 역할은 Entra에서 정합니다", "리소스 그룹마다 다른 역할은 줄 수 없습니다"], /조회자로 기록했지만 적용되지 않음[^]*다른 소유자만 변경/],
      ["en-US", ["At most this role", "Save the role again to apply it", "The role of a group is set in Entra", "A role cannot differ by resource group"], /Recorded as Reader, not in effect[^]*Only another Owner/],
    ]) {
      const page = await open(browser, origin, `/settings/iam${locale === "en-US" ? "?lang=en" : ""}`, { [IAM]: answer }, { locale });
      const row = (id) => page.locator(`#slIamUserTbody tr[data-sl-item-id="user:${id}"]`);
      await row("person-a").waitFor();
      for (const [i, note] of notes.entries()) assert.ok((await row(`person-${"abcd"[i]}`).innerText()).includes(note), `${locale}: ${await row(`person-${"abcd"[i]}`).innerText()}`);
      assert.match(await row(me.subject_id).innerText(), own);
      assert.equal(await row(me.subject_id).locator("button[data-iam-quick-assign-user], button[data-iam-revoke-user]").count(), 0);
      await row("person-a").locator("td").first().click();
      assert.ok((await drawerText(page)).includes(notes[0]));
      if (process.env.PICTURES) await page.waitForTimeout(400).then(() => page.screenshot({ path: path.join(process.env.PICTURES, `saved-roles-${locale}.png`) }));
      assert.deepEqual([page.errors, page.changes], [[], []]);
      await page.close();
    }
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

  async "a person is found by a part of the name, chosen by keyboard, and saved by the account ID"(browser, origin) {
    const SAVE = `POST ${IAM}/users`;
    const page = await open(browser, origin, "/settings/iam", { [IAM]: asOwner(), [DIRECTORY]: directory(), [SAVE]: { persisted: true } });
    await page.locator("#slIamUserTbody [data-sl-item-id]").first().waitFor();
    await page.click("#slIamToggleAssignUserBtn");
    const field = page.locator("#slIamUserSubject");
    const menu = page.locator("#slIamUserSubjectMenu");
    await field.pressSequentially("김민", { delay: 20 });
    await menu.locator(".cs-ac-item").nth(2).waitFor();
    // People of the same name differ by the email, and a guest is named as one.
    assert.deepEqual(await menu.locator(".cs-ac-sub").allInnerTexts(), ["minsu.kim@example.com", "minsu2@partner.example", "ops@example.com"]);
    assert.deepEqual(await menu.locator(".cs-ac-type").allInnerTexts(), ["게스트", "그룹"]);
    if (process.env.PICTURES) await page.screenshot({ path: path.join(process.env.PICTURES, "person-search.png") });
    await field.press("ArrowDown");
    await field.press("Enter");
    assert.equal(await field.inputValue(), "minsu2@partner.example");
    assert.equal(await page.inputValue("#slIamUserDisplayName"), "김민수");
    assert.match(await page.locator("#slIamUserSubjectPerson").innerText(), /김민수 · minsu2@partner\.example · 게스트/);
    // A name that is only typed is no account, and the name of the person before is gone.
    await field.fill("김민");
    assert.equal(await page.inputValue("#slIamUserDisplayName"), "");
    await field.press("Escape");
    await page.click("#slIamAssignUserBtn");
    assert.match(await page.locator("#slIamAssignUserFeedback").innerText(), /목록에서 고르거나/);
    assert.deepEqual(page.changes, []);
    await field.fill("");
    await field.pressSequentially("운영", { delay: 20 });
    await menu.locator(".cs-ac-item").filter({ hasText: "그룹" }).click();
    assert.equal(await page.inputValue("#slIamUserKind"), "group");
    await page.click("#slIamAssignUserBtn");
    assert.match(await page.locator(".sl-action-confirm").innerText(), /운영팀에게/);
    await confirm(page);
    await page.waitForFunction(() => document.getElementById("slIamAssignUserCard").hidden);
    assert.deepEqual(page.changes.map((c) => [c.sent.subject_id, c.sent.display_name, c.sent.principal_kind]), [[guid(23), "운영팀", "group"]]);
    assert.equal(await field.inputValue(), "");
    assert.deepEqual(page.errors, []);
  },

  async "a whole email that is typed means the account behind it"(browser, origin) {
    const SEND = `POST ${IAM}/requests`;
    const page = await open(browser, origin, "/settings/iam", { [IAM]: asOwner(), [DIRECTORY]: directory(), [SEND]: { persisted: true } });
    await page.click('[data-iam-subtab="iam-requests"]');
    await page.locator("#slIamInboxList .fp-state, #slIamInboxList [data-iam-req]").first().waitFor();
    await page.click("#slIamToggleNewReqBtn");
    await page.fill("#slIamReqTarget", "MINSU.KIM@example.com");
    await page.locator("#slIamReqTargetPerson", { hasText: "김민수" }).waitFor();
    await page.keyboard.press("Tab");
    assert.ok(await page.locator("#slIamReqTargetMenu").isHidden());
    await page.click("#slIamReqSubmitBtn");
    await confirm(page);
    await page.waitForFunction(() => document.getElementById("slIamNewReqCard").hidden);
    assert.deepEqual(page.changes.map((c) => c.sent.target_subject_id), [guid(21)]);
    assert.deepEqual(page.errors, []);
  },

  async "without the directory the reason is plain, and an email still works"(browser, origin) {
    const states = { denied: /찾을 권한이 없어[\s\S]*직접 입력해도 됩니다[\s\S]*User\.ReadBasic\.All, Group\.ReadBasic\.All/, signed_out: /로그인되어 있지 않아/, unreachable: /연결하지 못해/ };
    for (const [state, words] of Object.entries(states)) {
      const page = await open(browser, origin, "/settings/iam", { [IAM]: asOwner(), [DIRECTORY]: { items: [], more: false, people: state, groups: state } }, { viewport: { width: 390, height: 844 }, hasTouch: true });
      await page.locator("#slIamUserTbody [data-sl-item-id]").first().waitFor();
      await page.click("#slIamToggleAssignUserBtn");
      await page.fill("#slIamUserSubject", "nobody@example.com");
      const menu = page.locator("#slIamUserSubjectMenu");
      await menu.locator(".cs-ac-note").waitFor();
      assert.match(await menu.innerText(), words);
      const box = await menu.boundingBox();
      assert.ok(box.x >= 0 && box.x + box.width <= 390, JSON.stringify(box));
      if (process.env.PICTURES) await page.screenshot({ path: path.join(process.env.PICTURES, `person-search-${state}.png`) });
      await page.locator("#slIamUserSubject").press("Enter");
      await page.keyboard.press("Escape");
      await page.locator("#slIamAssignUserBtn").click();
      assert.match(await page.locator(".sl-action-confirm").innerText(), /nobody@example\.com/);
      assert.ok(await noOverflow(page));
      assert.deepEqual([page.errors, page.changes], [[], []]);
      await page.context().close();
    }
    const failed = await open(browser, origin, "/settings/iam", { [IAM]: asOwner(), [DIRECTORY]: 500 });
    await failed.locator("#slIamUserTbody [data-sl-item-id]").first().waitFor();
    await failed.click("#slIamToggleAssignUserBtn");
    await failed.fill("#slIamUserSubject", "kim");
    await failed.locator("#slIamUserSubjectMenu", { hasText: "검색하지 못했습니다" }).waitFor();
  },

  async "the English screen searches too, and never translates a name"(browser, origin) {
    const page = await open(browser, origin, "/settings/iam", { [IAM]: asOwner(), [DIRECTORY]: directory() });
    await page.evaluate(() => localStorage.setItem("fdai-console-v1-lang", "en"));
    await page.locator("#slIamUserTbody [data-sl-item-id]").first().waitFor();
    await page.locator("#fdaiLangToggle, [data-lang-toggle], .topbar button:text-is('KO')").first().click();
    await page.waitForFunction(() => document.documentElement.lang === "en");
    await page.click("#slIamToggleAssignUserBtn");
    const field = page.locator("#slIamUserSubject");
    assert.equal(await field.getAttribute("placeholder"), "Search by name or email");
    await field.pressSequentially("김민", { delay: 20 });
    await page.locator("#slIamUserSubjectMenu .cs-ac-item").nth(2).waitFor();
    await page.waitForTimeout(500);
    assert.deepEqual(await page.locator("#slIamUserSubjectMenu .cs-ac-name").allInnerTexts(), ["김민수", "김민수", "운영팀"]);
    assert.deepEqual(await page.locator("#slIamUserSubjectMenu .cs-ac-type").allInnerTexts(), ["Guest", "Group"]);
    assert.match(await page.locator("#slIamUserSubjectMenu").innerText(), /3 found/);
    await page.keyboard.press("Enter");
    await page.waitForTimeout(300);
    assert.equal(await page.locator("#slIamUserSubjectPerson").innerText(), "김민수 · minsu.kim@example.com");
    assert.deepEqual(page.errors, []);
  },

  async "the same search fills mail recipients, report recipients and incident owners"(browser, origin) {
    const page = await open(browser, origin, "/evidence/reports", { [DIRECTORY]: directory() });
    await page.waitForFunction(() => window.fdaiPeoplePicker);
    const put = (mode) => page.evaluate((m) => {
      document.querySelector("#probe")?.closest(".cs-ac-wrap, #probe").remove();
      document.querySelectorAll("#probeMenu").forEach((n) => n.remove());
      const input = Object.assign(document.createElement("input"), { id: "probe", type: "text" });
      input.dataset.personSearch = m;
      Object.assign(input.style, { position: "fixed", top: "80px", left: "80px", width: "300px", zIndex: 9000 });
      document.body.append(input);
      window.fdaiPeoplePicker.mount(input);
    }, mode);
    const pick = async (text) => {
      await page.locator("#probe").focus();
      await page.keyboard.type(text);
      await page.locator("#probeMenu .cs-ac-item").first().waitFor();
      await page.keyboard.press("Enter");
      return page.inputValue("#probe");
    };
    assert.equal(await page.getAttribute("#evRepSchedRecipients", "data-person-search"), "mails");
    await put("mails");
    assert.equal(await pick("first@example.com, 김민"), "first@example.com, minsu.kim@example.com");
    await put("mail");
    assert.equal(await pick("김민"), "minsu.kim@example.com");
    await put("label");
    assert.equal(await pick("김민"), "김민수 (minsu.kim@example.com)");
    const answer = page.evaluate(() => window.fdaiPeoplePicker.ask({ title: "담당자", action: "정하기" }));
    await page.locator("#fdaiPersonAskInput").pressSequentially("김민", { delay: 20 });
    await page.locator("#fdaiPersonAskInputMenu .cs-ac-item").first().click();
    if (process.env.PICTURES) await page.screenshot({ path: path.join(process.env.PICTURES, "person-ask.png") });
    await page.locator(".fdai-person-ask button[type=submit]").click();
    assert.equal(await answer, "김민수 (minsu.kim@example.com)");
    assert.deepEqual([page.errors, page.changes], [[], []]);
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

  async "after a removal the screen says which channels still need a step"(browser, origin) {
    const managed_users = [{ subject_id: guid(2), display_name: "박운영", role: "Reader", scope: "subscription", principal_kind: "user" }];
    const left_over = [
      { channel: "slack", questions: "blocked", sees: "alerts" },
      { channel: "telegram", questions: "unknown", sees: "alerts" },
      { channel: "alert_mail", questions: "none", sees: "mail" },
      { channel: "report_mail", questions: "none", sees: "unknown" },
    ];
    for (const lang of ["ko", "en"]) {
      const page = await open(browser, origin, `/settings/iam${lang === "en" ? "?lang=en" : ""}`, { [IAM]: asOwner({ managed_users }), [`POST ${IAM}/users/revoke`]: { persisted: true, left_over } }, { locale: lang === "en" ? "en-US" : "ko-KR" });
      const card = page.locator("#slIamLeftOverCard");
      await page.locator(`[data-iam-revoke-user="${guid(2)}"]`).click();
      assert.ok(await card.isHidden());
      await page.click("#slIamConfirmRevokeUserBtn");
      await card.waitFor();
      const said = await card.innerText();
      const expected = lang === "ko"
        ? [/박운영: 채널 접근은 따로 빼야 합니다/, /FDAI에 묻는 것은 막았습니다/, /연결한 사람을 확인할 수 없는 채팅/, /주소를 빼세요/, /이메일을 몰라/]
        : [/channels need a separate step/, /Questions to FDAI are blocked/, /not known who connected/, /Take it out\./, /email of this person is not known/];
      for (const words of expected) assert.match(said, words);
      if (lang === "en") assert.doesNotMatch(said.replace("박운영", ""), /[가-힣]/);
      assert.equal(await card.locator("li").count(), 4);
      if (process.env.PICTURES) await page.screenshot({ path: `${process.env.PICTURES}/left-over-${lang}.png` });
      await page.click("#slIamLeftOverClose");
      assert.ok(await card.isHidden());
      assert.deepEqual(page.errors, []);
    }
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

  async "a slow answer shows a skeleton and never a failure"(browser, origin) {
    await Promise.all(["status", "channels", "mail", "delivery"].map(async (tab) => {
      let answer;
      const page = await open(browser, origin, "/no/such/screen", { "/api/v1/settings/alert-desks": { places: [], may_change: true } }, { wait: new Promise((done) => { answer = done; }) });
      await page.addInitScript(() => {
        window.failures = [];
        setInterval(() => {
          for (const e of document.querySelectorAll("#slIntegrationsBadge, .sl-int .fp-state, .sl-int [role=alert], [data-connect-trouble]")) {
            if (e.checkVisibility() && /못했습니다|could not/i.test(e.textContent)) window.failures.push(e.textContent.trim().slice(0, 80));
          }
        }, 20);
      });
      await page.goto(`${origin}/settings/integrations?tab=${tab}`);
      await page.waitForTimeout(1500);
      if (tab === "channels") {
        assert.ok(await page.locator("#slA1Wait").isVisible());
        assert.ok(await page.locator("#slA1Panes").isHidden());
      }
      answer();
      await page.waitForFunction(() => document.querySelector("#slIntStatusList .fp-row") && document.getElementById("slA1Wait").hidden);
      assert.deepEqual(await page.evaluate(() => window.failures), [], tab);
      assert.deepEqual(page.errors, []);
    }));
    const failed = await open(browser, origin, "/settings/integrations?tab=channels", { "/api/v1/settings/integrations": 503, "/api/v1/settings/integrations/a1-channel": 503 });
    await failed.locator("#slA1Wait .fp-state button").waitFor();
  },

  async "Teams says what each way can do, and connects one way with a test"(browser, origin) {
    const API = "/api/v1/settings/integrations";
    const NEEDS = "/api/v1/settings/firewall-needs";
    const SAVE = `POST ${API}/a1-channel/teams-config`;
    const TEST = `POST ${API}/a1-channel/teams-send-test`;
    const CHECK = `POST ${NEEDS}/check`;
    const host = "default1.ab.environment.api.powerplatform.com";
    const address = `https://${host}/powerautomate/automations/direct/workflows/x/triggers/manual/paths/invoke?api-version=1&sig=abc`;
    const pair = (ko, en) => ({ ko, en });
    const needs = { network: "private", features: [{ id: "teams", name: pair("Teams", "Teams"), purpose: pair("알림", "Alerts"), hosts: ["*.api.powerplatform.com", "*.logic.azure.com"], ports: "TCP 443", own_address: pair("", ""), alternative: pair("", ""), inbound: pair("", ""), testable: 0 }] };
    const none = { ready: false, webhook_configured: false, webhook_url_masked: null, channel_id: null, channel_name: null, can_send_test_card: false, missing_requirements: ["webhook_url"] };
    const withTeams = (teams) => (b) => ({ ...b, a1_bidirectional: { ...b.a1_bidirectional, teams } });
    const saved = { ok: true, a1_bidirectional: { active_provider: "teams", teams: { ...none, ready: true, webhook_configured: true, can_send_test_card: true, missing_requirements: [] } } };
    const SENT = "/api/v1/operations/conversation-delivery";
    const sent = (state, last_error_code = null) => ({ items: [{ delivery_id: `dlv-${state}`, channel_kind: "teams", state, last_error_code, attempt_count: 1, created_at: "2026-12-16T00:05:12Z" }], breakers: [] });
    const answers = { [SENT]: sent("failed", "webhook_transport_error"), [API]: withTeams(none), [`${API}/a1-channel`]: withTeams(none), [NEEDS]: needs, [SAVE]: saved, [TEST]: [502, { ok: false, error_code: "webhook_transport_error", blocked: { host, port: 443, cause: "no_answer" } }] };
    const start = async (lang, options) => {
      const page = await open(browser, origin, `/settings/integrations?tab=channels&lang=${lang}`, answers, options);
      await page.click('[data-a1-provider="teams"]');
      await page.locator('[data-connect-choice="teams"] input').first().waitFor();
      return page;
    };
    const page = await start("ko", { permissions: ["clipboard-read", "clipboard-write"] });
    const choice = page.locator('[data-connect-choice="teams"]');
    assert.match(await choice.innerText(), /단방향[\s\S]*채널에서 질문하거나 승인할 수 없습니다[\s\S]*양방향[\s\S]*채널에서 FDAI를 불러 묻는 것은 아직 없습니다/);
    assert.ok(await page.locator('[data-connect-part="teams:oneway"]').isVisible());
    assert.ok(await page.locator('[data-connect-part="teams:twoway"]').isHidden());
    const network = page.locator('[data-connect-network="teams"]');
    assert.match(await network.innerText(), /\*\.api\.powerplatform\.com[\s\S]*필요 없음/);
    await network.getByRole("button", { name: "요청 내용 복사" }).click();
    assert.match(await page.evaluate(() => navigator.clipboard.readText()), /\*\.logic\.azure\.com/);
    await choice.locator('input[value="twoway"]').check();
    assert.ok(await page.locator('[data-connect-part="teams:oneway"]').isHidden());
    assert.doesNotMatch(await network.innerText(), /powerplatform/);
    await choice.locator('input[value="oneway"]').check();
    assert.deepEqual(page.changes, [], "choosing changes nothing");

    // The guide names the search word, the template to choose and the words that confirm it.
    assert.match(await page.innerText("#slTeamsStep1Panel"), /webhook[\s\S]*채널에 웹후크 알림 보내기[\s\S]*누구나[\s\S]*특정 사용자/);
    await page.click("#slTeamsStep1NextBtn");
    await page.fill("#slA1TeamsWebhookInput", "https://example.webhook.office.com/webhookb2/x");
    await page.click("#slA1TeamsSaveConfigBtn");
    assert.deepEqual(page.changes, [], "a retired address is not saved");
    await page.fill("#slA1TeamsWebhookInput", address);
    // The network is blocked: the server and the reason are named, and the address stays saved.
    await page.click("#slA1TeamsSaveConfigBtn");
    await page.waitForFunction((h) => document.querySelector('[data-connect-part="teams:oneway"]').innerText.includes(h), host);
    assert.deepEqual(page.changes.map((c) => c.to), [SAVE, TEST]);
    const tile = page.locator('[data-a1-state="teams"]');
    await page.waitForFunction(() => !/연결 안 함/.test(document.querySelector('[data-a1-state="teams"]').textContent));
    // A test that Teams took is only a success once a person sees the card.
    assert.ok(await page.locator('[data-connect-trouble="teams"]').isVisible());
    answers[TEST] = { ok: true };
    answers[SENT] = sent("delivered");
    await page.click("#slA1TeamsSendTestBtn");
    await page.locator("#slTeamsSeenBtn").waitFor();
    await page.click("#slTeamsNotSeenBtn");
    assert.match(await page.innerText('[data-connect-part="teams:oneway"]'), /실행 기록/);
    await page.click("#slTeamsSeenBtn");
    // The new record ends the trouble without a new visit.
    await page.locator('[data-connect-trouble="teams"]').waitFor({ state: "hidden" });
    assert.match(await tile.innerText(), /^전달됨$/);
    assert.ok(await noOverflow(page));
    assert.deepEqual(page.errors, []);

    const phone = await start("en", { viewport: { width: 390, height: 844 }, colorScheme: "dark" });
    for (const kind of ["teams", "slack", "telegram"]) {
      await phone.click(`[data-a1-provider="${kind}"]`);
      for (const way of ["oneway", "twoway"]) {
        await phone.locator(`[data-connect-choice="${kind}"] input[value="${way}"]`).check();
        assert.doesNotMatch(await phone.innerText("#slIntChannelsCard"), /[가-힣]/, `${kind} ${way}`);
        assert.ok(await noOverflow(phone), `${kind} ${way}`);
      }
    }
    assert.deepEqual([phone.errors, phone.changes], [[], []]);
  },

  async "PagerDuty, ServiceNow and the state of Azure alerts are connected in place"(browser, origin) {
    const API = "/api/v1/settings/alert-desks";
    const place = (id, more = {}) => ({ id, ...(id === "pagerduty" ? { region: "us" } : {}), set: false, used: false, ok_at: null, problem: null, problem_at: null, principal: null, scope: null, going: null, ...more });
    const view = (...places) => ({ places: ["pagerduty", "servicenow", "azure"].map((id) => places.find((p) => p.id === id) || place(id)), may_change: true });
    const picture = async (page, name) => { if (process.env.PICTURES) await page.screenshot({ path: path.join(process.env.PICTURES, `desks-${name}.png`), fullPage: true }); };
    const on = place("pagerduty", { set: true, used: true, reads: true, region: "us", ok_at: 1767200000, going: 2 });
    const answers = { [API]: view(), [`POST ${API}`]: [400, { ok: false, error_code: "key_invalid" }] };
    const page = await open(browser, origin, "/settings/integrations", answers);
    const row = page.locator('[data-sl-item-id="integration:alert-desks"]');
    await row.waitFor();
    assert.match(await row.innerText(), /연결 안 함[\s\S]*장애 대응 도구/);
    await row.click();
    assert.match(await drawerText(page), /PagerDuty[\s\S]*ServiceNow[\s\S]*Azure 경고 상태/);
    await page.locator(DRAWER).getByText("장애 대응 도구 설정").click();
    await page.click("#slDesk-pagerduty > summary");
    await page.fill("#slDesk-pagerduty-key", "short");
    await page.click("#slDesk-pagerduty-save");
    await page.waitForSelector("#slDesk-pagerduty-key[aria-invalid]");
    assert.match(await page.innerText("#slDesk-pagerduty"), /32자로 된 연동 키/);
    assert.equal(await page.inputValue("#slDesk-pagerduty-key"), "short");
    answers[`POST ${API}`] = [502, { ok: false, error_code: "desk_sign_in_refused" }];
    await page.fill("#slDesk-pagerduty-key", "a".repeat(32));
    await page.click("#slDesk-pagerduty-save");
    await page.getByText("저장하지 않았습니다. PagerDuty가 키를").waitFor();
    answers[`POST ${API}`] = { ok: true, checked: "ok", ...view(on) };
    await page.click("#slDesk-pagerduty-save");
    await page.locator("#slDesk-pagerduty .fp-badge", { hasText: "연결됨" }).waitFor();
    assert.deepEqual(page.changes.at(-1).sent, { place: "pagerduty", on: true, key: "a".repeat(32), region: "us" });
    assert.match(await page.innerText("#slDesk-pagerduty"), /지금 함께 처리 중인 알림 2개/);
    assert.equal(await page.inputValue("#slDesk-pagerduty-key"), "");

    // A missing right names the identity and brings the commands for a role that changes only this state.
    answers[`POST ${API}`] = { ok: true, checked: null, ...view(on, place("azure", { set: true, used: true, problem: "desk_not_allowed", problem_at: 1767200000, principal: guid(5), scope: `/subscriptions/${guid(6)}` })) };
    await page.click("#slDesk-azure > summary");
    await page.click("#slDesk-azure-save");
    await page.locator("#slDesk-azure pre").waitFor();
    const commands = await page.innerText("#slDesk-azure pre");
    assert.ok(commands.includes(guid(5)) && commands.includes("alerts/changestate/action") && !commands.includes("Contributor"), commands);
    await page.click("#slDesk-servicenow > summary");
    await picture(page, "ko");

    answers[`POST ${API}`] = { ok: true, checked: null, ...view() };
    await page.getByRole("button", { name: "연결 끊기" }).click();
    await page.getByRole("button", { name: "한 번 더 누르면 연결을 끊습니다" }).click();
    await page.locator("#slDesk-pagerduty .fp-badge", { hasText: "연결 안 함" }).waitFor();
    assert.deepEqual(page.changes.at(-1).sent, { place: "pagerduty", on: false });
    assert.ok(await noOverflow(page));
    assert.deepEqual(page.errors, []);

    const phone = await open(browser, origin, "/settings/integrations?tab=channels&lang=en", { [API]: view(on, place("servicenow", { set: true, used: false, address: "https://example.service-now.com" })) }, { viewport: { width: 390, height: 844 }, colorScheme: "dark" });
    await phone.evaluate(() => localStorage.setItem("fdai_v1_lang", "en"));
    await phone.reload();
    for (const id of ["pagerduty", "servicenow", "azure"]) await phone.click(`#slDesk-${id} > summary`);
    assert.doesNotMatch(await phone.innerText("#slAlertDesksCard"), /[가-힣]/);
    assert.match(await phone.innerText("#slDesk-servicenow"), /Not sending[\s\S]*only an FDAI installed in Azure/);
    for (const id of ["pagerduty", "servicenow"]) {
      const body = await phone.innerText(`#slDesk-${id}`);
      assert.ok(body.indexOf("It sends the title and text of the alert, the resource name and the address") > 0 && body.indexOf("It sends") < body.indexOf("Save and check"), `${id} says what leaves before the button`);
    }
    assert.ok(await noOverflow(phone));
    await picture(phone, "en-phone");
    assert.deepEqual([phone.errors, phone.changes], [[], []]);
  },

  async "a Telegram chat is connected by pressing Start"(browser, origin) {
    const API = "/api/v1/settings/integrations";
    const SAVE = `POST ${API}/a1-channel/telegram-config`;
    const token = `123456789:${"A".repeat(35)}`;
    const telegram = { ready: false, bot_token_configured: true, bot_token_masked: "123456789:****", chat_id: null, chat_name: null, alerts_enabled: false };
    const chosen = { ...telegram, ready: true, chat_id: "-1001", chat_name: "야간 당직 <b>", alerts_enabled: true, questions: "group" };
    const mine = { ...telegram, ready: true, chat_id: "7", chat_name: "김운영", questions: "on" };
    const answers = {
      [SAVE]: { ok: true, a1_bidirectional: { active_provider: "slack", telegram } },
      [`POST ${API}/a1-channel/telegram-chats`]: { ok: true, bot_user_name: "fdai_bot", chats: [{ id: "7", name: "김운영", kind: "private" }, { id: "-1001", name: "야간 당직 <b>", kind: "supergroup" }] },
      [`POST ${API}/a1-channel/telegram-send-test`]: { ok: true },
    };
    const CHATS = `POST ${API}/a1-channel/telegram-chats`;
    const TEST = `POST ${API}/a1-channel/telegram-send-test`;
    const found = answers[CHATS];
    answers[CHATS] = { ...found, chats: [] };
    const page = await open(browser, origin, "/settings/integrations?tab=channels", answers);
    const picture = async (name) => { if (process.env.PICTURES) await page.screenshot({ path: path.join(process.env.PICTURES, `telegram-${name}.png`) }); };
    await page.waitForFunction(() => document.querySelector("#slIntStatusList .fp-row"));
    for (const kind of ["teams", "slack", "telegram"]) {
      const tile = page.locator(`[data-a1-provider="${kind}"]`);
      assert.ok((await tile.locator("svg.sl-brand").boundingBox()).width >= 20, `${kind} has its mark`);
      assert.ok((await tile.locator(".fp-badge").innerText()).trim(), `${kind} shows its state`);
    }
    await page.click('[data-a1-provider="telegram"]');
    await picture("1");
    await page.click("#slA1TelegramSaveTokenBtn");
    assert.match(await page.innerText("#slA1TelegramTokenFeedback"), /봇 토큰을 입력/);
    await page.fill("#slA1TelegramTokenInput", token);
    await page.click("#slA1TelegramSaveTokenBtn");
    // Pressing Start in Telegram is enough: the chat comes back with the code of the link.
    await page.waitForSelector("#slA1TelegramOpenBot[href]");
    const code = (await page.getAttribute("#slA1TelegramOpenBot", "href")).match(/^https:\/\/t\.me\/fdai_bot\?start=([0-9a-f]{32})$/)?.[1];
    assert.ok(code);
    assert.equal(await page.getAttribute("#slA1TelegramAddToGroup", "href"), `https://t.me/fdai_bot?startgroup=${code}`);
    assert.equal(await page.inputValue("#slA1TelegramTokenInput"), "");
    assert.match(await page.innerText("#slA1TelegramChatFeedback"), /자동으로 연결/);
    await picture("2-waiting");
    answers[CHATS] = [504, { ok: false, error_code: "telegram_timeout" }];
    await page.waitForSelector('#slA1TelegramChatFeedback[data-tone="bad"]');
    answers[SAVE] = { ok: true, a1_bidirectional: { active_provider: "slack", telegram: mine } };
    answers[CHATS] = { ...found, chats: [{ ...found.chats[0], code }] };
    await page.waitForSelector("#slA1TelegramConnectedSummary");
    await page.waitForSelector('#slA1TelegramTestFeedback[data-tone="good"]');
    assert.match(await page.innerText("#slA1TelegramSummaryHeadline"), /김운영 채팅에 연결됨/);
    assert.match(await page.innerText("#slA1TelegramSummaryQuestions"), /FDAI가 답합니다/);
    await picture("3");
    // Another chat is chosen by hand, and the used code does not bring the old one back.
    answers[CHATS] = { ...found, chats: [{ ...found.chats[0], code }, found.chats[1]] };
    await page.click("#slA1TelegramSummaryChatBtn");
    await page.waitForSelector(".sl-tg-chat");
    await page.waitForTimeout(2500);
    assert.equal(await page.locator(".sl-tg-chat").count(), 2);
    assert.match(await page.locator(".sl-tg-chat", { hasText: "김운영" }).innerText(), /지금 연결됨/);
    await picture("2");
    answers[SAVE] = { ok: true, a1_bidirectional: { active_provider: "slack", telegram: chosen } };
    answers[TEST] = [502, { ok: false, error_code: "telegram_chat_forbidden" }];
    await page.locator(".sl-tg-chat", { hasText: "야간 당직 <b>" }).getByRole("button").click();
    await page.waitForSelector('#slA1TelegramTestFeedback[data-tone="bad"]');
    assert.match(await page.innerText("#slA1TelegramTestFeedback"), /글을 쓸 수 없습니다/);
    assert.match(await page.innerText("#slA1TelegramSummaryHeadline"), /야간 당직 <b>/);
    assert.match(await page.innerText("#slA1TelegramSummaryQuestions"), /그룹에서는 받지 않습니다/);
    answers[TEST] = { ok: true };
    await page.click("#slA1TelegramSummaryTestBtn");
    await page.waitForSelector('#slA1TelegramTestFeedback[data-tone="good"]');
    const saves = page.changes.filter((c) => c.to === SAVE).map((c) => c.sent);
    assert.deepEqual(saves, [{ bot_token: token }, { chat_id: "7", chat_name: "김운영" }, { chat_id: "-1001", chat_name: "야간 당직 <b>" }]);
    assert.deepEqual(page.changes.filter((c) => c.to === TEST).map((c) => c.sent.welcome), [true, true, false]);
    await page.click('[data-int-tab="status"]');
    await page.click('[data-sl-item-id="integration:telegram"]');
    const text = await drawerText(page);
    assert.match(text, /야간 당직 <b>/);
    assert.ok(!text.includes(token));
    await picture("4");
    assert.ok(await noOverflow(page));
    assert.deepEqual(page.errors, []);
    const english = await open(browser, origin, "/settings/integrations?tab=channels&lang=en", { [API]: (b) => ({ ...b, a1_bidirectional: { ...b.a1_bidirectional, telegram } }) });
    await english.waitForFunction(() => document.querySelector("#slIntStatusList .fp-row"));
    await english.click('[data-a1-provider="telegram"]');
    assert.doesNotMatch(await english.innerText("#slIntChannelsCard"), /[가-힣]/);
    if (process.env.PICTURES) await english.screenshot({ path: path.join(process.env.PICTURES, "telegram-en.png") });
  },

  async "the settings link of a connection opens its settings"(browser, origin) {
    for (const [id, tab, card] of [["integration:telegram", "channels", "#slA1TelegramPane"], ["integration:slack", "channels", "#slA1SlackPane"], ["integration:teams", "channels", "#slA1TeamsPane"], ["integration:email-advisory", "mail", "#slGraphMailCard"]]) {
      const page = await open(browser, origin, "/settings/integrations");
      await page.click(`[data-sl-item-id="${id}"]`);
      await page.locator("#fdaiPartsDrawer .ov-dr-action").first().click();
      await page.waitForSelector(card);
      await page.waitForTimeout(500);
      assert.ok(await page.locator(card).isVisible(), id);
      assert.equal(new URL(page.url()).searchParams.get("tab"), tab, id);
      assert.deepEqual(page.errors, [], id);
      await page.close();
    }
  },

  async "a connection shows its firewall addresses, a request text and a test"(browser, origin) {
    const NEEDS = "/api/v1/settings/firewall-needs";
    const pair = (ko, en) => ({ ko, en });
    const none = pair("", "");
    const feature = (id, name, more) => ({ id, name: pair(name, name), purpose: pair("알림을 보냅니다.", "Sends alerts."), hosts: [], ports: "TCP 443", own_address: none, alternative: none, inbound: none, testable: 0, ...more });
    const catalog = { features: [
      feature("slack", "Slack", { hosts: ["slack.com", "hooks.slack.com"], testable: 2, inbound: pair("들어오는 연결은 필요 없습니다.", "No inbound connection is needed.") }),
      feature("mail-logic-app", "Logic App", { hosts: ["*.logic.azure.com"] }),
      feature("mail-communication-services", "ACS", { hosts: ["*.communication.azure.com"] }),
      feature("mail-smtp", "SMTP", { ports: "TCP 587", own_address: pair("메일 서버 주소", "The address of your mail server") }),
    ] };
    const checked = { feature: "slack", items: [{ host: "slack.com", port: 443, open: true, cause: null }, { host: "hooks.slack.com", port: 443, open: false, cause: "no_answer" }] };
    for (const [query, lang] of [["", "ko"], ["?lang=en", "en"]]) {
      const page = await open(browser, origin, `/settings/integrations${query}`, { [NEEDS]: catalog, [`POST ${NEEDS}/check`]: checked }, { permissions: ["clipboard-read", "clipboard-write"] });
      await page.click('[data-sl-item-id="integration:slack"]');
      const box = page.locator(`${DRAWER} .sl-fw`);
      await box.locator(".fp-copy-text").waitFor();
      assert.match(await box.innerText(), /hooks\.slack\.com {2}TCP 443/);
      assert.deepEqual(page.changes, [], "nothing is tested before the click");
      await box.locator("button").first().click();
      await box.locator(".fp-row").nth(1).waitFor();
      assert.deepEqual(page.changes, [{ to: `POST ${NEEDS}/check`, sent: { feature: "slack" } }]);
      assert.match(await box.innerText(), lang === "ko" ? /열림[\s\S]*막힘/ : /Open[\s\S]*Blocked/);
      await box.locator("button").last().click();
      const copied = await page.evaluate(() => navigator.clipboard.readText());
      assert.match(copied, /- slack\.com {2}TCP 443\n- hooks\.slack\.com {2}TCP 443/);
      if (lang === "en") assert.doesNotMatch(`${await box.innerText()}${copied}`, /[가-힣]/);
      if (process.env.PICTURES) await page.locator(DRAWER).screenshot({ path: path.join(process.env.PICTURES, `firewall-${lang}.png`) });
      await page.keyboard.press("Escape");
      await page.click('[data-sl-item-id="integration:email-advisory"]');
      await box.locator(".fp-copy-text").nth(2).waitFor();
      assert.match(await box.innerText(), /TCP 587/);
      assert.deepEqual(page.errors, []);
      await page.close();
    }
    const page = await open(browser, origin, "/settings/integrations", { [NEEDS]: catalog, [`POST ${NEEDS}/check`]: 403 });
    await page.click('[data-sl-item-id="integration:slack"]');
    await page.locator(`${DRAWER} .sl-fw button`).first().click();
    await page.waitForFunction(() => /권한이 없습니다/.test(document.querySelector(".sl-fw [role=status]")?.textContent));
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

  async "each Azure account stands under its real name with a link to the Azure portal"(browser, origin) {
    const SUB = guid(71), ARM = `/subscriptions/${SUB}/resourceGroups/rg-app/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-sample-core`;
    const answers = { [`${IAM}/identities`]: (b) => {
      const seen = b.deployment_identities.identities.find((i) => i.observed_instances.length);
      Object.assign(seen.observed_instances[0], { name: "id-sample-core", resource_group: "rg-app", resource_id: ARM });
      seen.observed_instances.length = 1;
      return b;
    } };
    for (const width of [1440, 390]) {
      const page = await open(browser, origin, "/settings/iam?tab=iam-identities", answers, { viewport: { width, height: 900 } });
      const row = page.locator("#slIamIdentitiesTbody tr", { hasText: "id-sample-core" });
      await row.waitFor();
      const link = row.locator("a", { hasText: "Azure Portal" });
      assert.match(await link.getAttribute("href"), new RegExp(`^https://portal\\.azure\\.com/#@[^/]*/resource${ARM}/overview$`));
      assert.deepEqual([await link.getAttribute("target"), await link.getAttribute("rel")], ["_blank", "noopener noreferrer"]);
      // Nothing above the tabs, the chosen tab in sight, and no scrollbar beside the tabs.
      const bar = await page.evaluate(() => {
        const tabs = document.getElementById("slIamSubtabs"), box = tabs.getBoundingClientRect(), on = tabs.querySelector(".is-active").getBoundingClientRect();
        const above = [...document.querySelectorAll('[data-panel-id="settings-iam"] .fp-figures')].filter((e) => e.checkVisibility() && e.getBoundingClientRect().top < box.top).length;
        return { above, inSight: on.left >= box.left - 1 && on.right <= box.right + 1, scrolls: /auto|scroll/.test(getComputedStyle(tabs).overflowY) && tabs.scrollHeight > tabs.clientHeight };
      });
      assert.deepEqual(bar, { above: 0, inSight: true, scrolls: false });
      assert.ok(await noOverflow(page));
      await row.locator("td").first().click();
      assert.match(await drawerText(page), /^id-sample-core\n[^]*Azure Portal에서 권한 확인[^]*권한/);
      assert.deepEqual([page.errors, page.changes], [[], []]);
    }
    const page = await open(browser, origin, "/settings/iam");
    await page.waitForFunction(() => window.FdaiParts?.portal);
    const made = await page.evaluate((id) => [`${id}/federatedIdentityCredentials/x`, "", "sample"].map((ref) => window.FdaiParts.portal(ref)), ARM);
    assert.match(made[0], /id-sample-core\/overview$/);
    assert.deepEqual(made.slice(1), ["", ""]);
  },

  async "each subscription says what FDAI can do there, and a permission to change that nobody used can go"(browser, origin) {
    const GAPS = "/api/v1/settings/access-gaps";
    const can = (read, logs, cost, change, missing = []) => ({ read: { state: read, missing: [] }, logs: { state: logs, missing }, cost: { state: cost, missing: [] }, change: { state: change, missing: [] } });
    const answer = (b) => {
      const gap = { ...b.missing[0], role: "Log Analytics Reader" };
      const unused = { ...b.missing[0], key: "b1", change: "revoke", reason: "unused", role: "Tag Contributor", name: "id-runner", effect: { ko: "90일 동안 이 권한으로 바꾼 것이 없습니다.", en: "Nothing was changed with this permission for 90 days." } };
      return { ...b, missing: [gap], removable: [unused], use_is_known: false, subscriptions: [{ id: guid(81), name: "sub-main", ...can("yes", "part", "yes", "part", [gap.key]) }, { id: guid(82), name: "sub-new", ...can("no", "no", "no", "no") }, ...Array.from({ length: 40 }, (_, n) => ({ id: guid(100 + n), name: `sub-fine-${n}`, ...can("yes", "yes", "yes", "no") }))] };
    };
    for (const [lang, width] of [["ko", 1440], ["en", 1440], ["ko", 390]]) {
      const page = await open(browser, origin, `/settings/iam?tab=iam-identities${lang === "en" ? "&lang=en" : ""}`, { [GAPS]: answer }, { viewport: { width, height: 900 }, locale: lang === "en" ? "en-US" : "ko-KR" });
      const row = page.locator("#slIamIdSubMatrixBody tr", { hasText: "sub-main" });
      await row.waitFor();
      const cells = async (r) => (await r.locator("td").allInnerTexts()).slice(1, 5);
      if (lang === "en") assert.deepEqual(await cells(row), ["Yes", "In part · Give", "Yes", "In part"]);
      else {
        assert.deepEqual(await cells(row), ["됨", "일부 · 권한 주기", "됨", "일부"]);
        assert.deepEqual(await cells(page.locator("#slIamIdSubMatrixBody tr", { hasText: "sub-new" })), ["안 됨", "안 됨", "안 됨", "안 됨"]);
        assert.match(await page.locator("#slIamIdUseNote").innerText(), /90일[^]*변경 기록 채우기/);
        assert.match(await page.locator("#slIamIdExtraBody").innerText(), /90일 미사용[^]*Tag Contributor/);
      }
      // Many subscriptions stay short, and what does not work is in sight.
      const lines = page.locator("#slIamIdSubMatrixBody tr[data-sub-matrix-id]");
      assert.ok((await lines.count()) < 15);
      assert.match(await lines.first().innerText(), /sub-new/);
      await page.locator("#slIamIdSubMatrixBody .fp-more").click();
      assert.equal(await lines.count(), 44);
      assert.ok(await noOverflow(page));
      if (process.env.PICTURES) { await page.locator("#slIamIdSubMatrixWrap").scrollIntoViewIfNeeded(); await page.screenshot({ path: path.join(process.env.PICTURES, `subscriptions-${lang}-${width}.png`) }); }
      // The button opens the missing permission and filters nothing.
      await row.locator("button").click();
      assert.match(await drawerText(page), /Log Analytics Reader/);
      assert.equal(await row.getAttribute("aria-selected"), "false");
      assert.deepEqual([page.errors, page.changes], [[], []]);
      await page.context().close();
    }
  },

  async "a role is changed from the detail panel although nothing has to be done"(browser, origin) {
    const managed_users = [{ subject_id: guid(2), display_name: "박운영", role: "Reader", scope: "subscription", principal_kind: "user" }];
    const page = await open(browser, origin, "/settings/iam", { [IAM]: asOwner({ managed_users }) });
    const show = async () => { await page.locator("#slIamUserTbody tr", { hasText: "박운영" }).locator("td").first().click(); return drawerText(page); };
    assert.match(await show(), /할 일은 없습니다[^]*바꾸기[^]*역할 변경[^]*역할 회수/);
    await page.locator(DRAWER).getByRole("button", { name: "역할 회수" }).click();
    assert.equal(await page.inputValue("#slIamRevokeUserSubject"), "박운영");
    await show();
    await page.locator(DRAWER).getByRole("button", { name: "역할 변경" }).click();
    await page.locator("#slIamAssignUserCard").waitFor();
    assert.deepEqual([page.errors, page.changes], [[], []]);
  },

  async "a policy is changed in its row and opens no detail panel"(browser, origin) {
    const page = await open(browser, origin, "/settings/runtime?item=policy:turn-budget");
    const row = page.locator(".settings-row", { has: page.locator("#slCostAlertMin") });
    await row.locator(".wb-item-title, .settings-row-title, .wb-item-sub").first().click();
    assert.ok(!(await page.locator(DRAWER).isVisible()));
    assert.deepEqual([page.errors, page.changes], [[], []]);
  },

  async "the fast model for chat is chosen from its detail panel"(browser, origin) {
    const page = await open(browser, origin, "/settings/models");
    await page.locator("#slT1LatencyTbody [data-t1-deployment]").first().waitFor();
    // The invented answers hide the names, so one fast model gets the name of a model that the chat offers.
    const model = await page.evaluate(() => {
      const row = document.querySelectorAll("#slT1LatencyTbody [data-t1-deployment]")[1], name = row.dataset.t1Deployment, chat = document.getElementById("slNarratorSelect");
      if (![...chat.options].some((o) => o.value === name)) chat.add(new Option(name, name));
      return name;
    });
    await page.locator("#slT1LatencyTbody [data-t1-deployment]").nth(1).locator("td").nth(1).click();
    assert.match(await drawerText(page), /바꾸기/);
    assert.equal(await page.locator(`${DRAWER} button:disabled`).count(), 0);
    const use = page.locator(DRAWER).getByRole("button", { name: "채팅 답변에 사용" });
    await use.click();
    for (let i = 0; i < 40 && !page.changes.length; i += 1) await page.waitForTimeout(100);
    assert.equal(page.changes.length, 1);
    assert.ok(JSON.stringify(page.changes[0].sent).includes(model), JSON.stringify(page.changes[0]));
    assert.deepEqual(page.errors, []);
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

  async "changes, alerts, incidents, code security and owners show people by name"(browser, origin) {
    const known = guid(91), unknown = guid(92), name = "김운영";
    const fixture = (api) => {
      const all = [FIXTURES.lite, FIXTURES.roundTwo].find((f) => f[api]);
      return structuredClone(all[api]);
    };
    const [requests, calendar, alerts, incidents, security, owners] = ["changes/requests", "changes/calendar", "operations/alert-quality", "operations/incidents", "operations/security", "agents/handover"].map((p) => fixture(`/api/v1/${p}`));
    const change = requests.items[0], freeze = calendar.windows[0], alert = alerts.data.operational_alerts[0];
    Object.assign(change, { requested_by: known, requested_by_name: name });
    change.records = [{ action: "register", actor: known, actor_name: name, at_ms: 1798492800000 }, { action: "approve", actor: unknown, at_ms: 1798496400000 }];
    freeze.records = [{ action: "register", actor: known, actor_name: name, at_ms: 1798492800000 }];
    Object.assign(alert, { acknowledged_by: known, acknowledged_by_name: name });
    const incident = incidents.data.items[0];
    incident.interventions = [{ key: "k1", action: "guidance", reason: "확인함", actor: "local-azure-cli:kim@example.com", actor_name: name, recorded_at: "2026-12-29T00:00:00Z" },
      { key: "k2", action: "close", actor: unknown, recorded_at: "2026-12-29T01:00:00Z" }];
    const finding = security.data.code_security_issues[0];
    finding.earlier_decision = { decision: "accepted_risk", rationale: "확인함", actor_oid: known, actor_oid_name: name, approver_oid: unknown, created_at: "2026-12-28T00:00:00Z", expired: true };
    const agent = Object.keys(owners.data.steward_overrides)[0];
    Object.assign(owners.data.steward_overrides[agent], { updated_by: known, updated_by_name: name });
    const answers = { "/api/v1/changes/requests": requests, "/api/v1/changes/calendar": calendar, "/api/v1/changes/unauthorized": fixture("/api/v1/changes/unauthorized"), "/api/v1/changes/policies": fixture("/api/v1/changes/policies"),
      "/api/v1/operations/alert-quality": alerts, "/api/v1/operations/incidents": incidents, "/api/v1/operations/security": security, "/api/v1/agents/handover": owners };
    const cases = [
      ["change", `/operations/change-requests?item=${change.change_id}`, true],
      ["freeze", `/operations/change-calendar?item=${freeze.window_id}`, false],
      ["alert", `/operations/alert-quality?item=${encodeURIComponent(alert.alert_id)}`, false],
      ["incident", `/operations/incidents?item=${encodeURIComponent(incident.correlation_id)}`, true],
      ["code", `/operations/code-security?item=${encodeURIComponent(finding.issue_id)}`, true],
      ["owner", `/agents/handover?item=${agent.toLowerCase()}`, false],
    ];
    const failed = [];
    for (const [what, url, hasUnknown] of cases) {
      const page = await open(browser, origin, url, answers);
      // An incident opens as a page of its own; the others open the drawer.
      const inPage = page.locator("main").getByText(name).first();
      const shown = await (what === "incident" ? inPage.waitFor().then(() => page.locator("main").innerText()) : drawerText(page)).catch((e) => `not open: ${e.message}`);
      if (process.env.PICTURES) {
        await page.waitForTimeout(600);
        await (what === "incident" ? inPage : page.locator(DRAWER).getByText(name).first()).scrollIntoViewIfNeeded().catch(() => {});
        await page.screenshot({ path: path.join(process.env.PICTURES, `people-${what}.png`) });
      }
      const wrong = [!shown.includes(name) && "no name", (shown.includes(known) || shown.includes(unknown) || /local-azure-cli/.test(shown)) && "raw account",
        hasUnknown && !shown.includes(`이름을 모르는 계정 (${unknown.slice(0, 8)}…)`) && "unknown account", page.errors.length && page.errors.join()].filter(Boolean);
      if (wrong.length) failed.push(`${what}: ${wrong.join(", ")}\n${shown.slice(0, 900)}`);
      await page.context().close();
    }
    assert.deepEqual(failed, []);
  },

  async "an alert shows who takes it in the other tools"(browser, origin) {
    const alerts = structuredClone(FIXTURES.lite["/api/v1/operations/alert-quality"]);
    const alert = (alerts.data || alerts).operational_alerts[0];
    alert.desks = [
      { place: "pagerduty", state: "acknowledged", who: "김운영", number: "#1234", link: "https://example.pagerduty.com/incidents/Q1", note: "", problem: null },
      { place: "servicenow", state: "open", who: "", number: "INC0010001", link: "https://example.service-now.com/nav_to.do?uri=incident.do", note: "VM restarted", problem: null },
      { place: "azure", state: "open", who: "", number: "", link: "", note: "", problem: "desk_not_allowed" },
    ];
    for (const [lang, want] of [["ko", /다른 도구에서의 처리[\s\S]*PagerDuty #1234[\s\S]*김운영[\s\S]*확인함[\s\S]*ServiceNow INC0010001[\s\S]*VM restarted[\s\S]*아직 확인 안 함[\s\S]*Azure Monitor[\s\S]*보내지 못함/], ["en", /In your other tools[\s\S]*Acknowledged[\s\S]*Not acknowledged[\s\S]*Not sent/]]) {
      const page = await open(browser, origin, `/operations/alert-quality?item=${encodeURIComponent(alert.alert_id)}&lang=${lang}`, { "/api/v1/operations/alert-quality": alerts }, lang === "en" ? { viewport: { width: 390, height: 844 } } : {});
      assert.match(await drawerText(page), want);
      const link = page.locator(DRAWER).locator('a[href="https://example.pagerduty.com/incidents/Q1"]');
      assert.equal(await link.count(), 1);
      if (process.env.PICTURES) { await link.scrollIntoViewIfNeeded(); await page.waitForTimeout(500); await page.screenshot({ path: path.join(process.env.PICTURES, `desks-alert-${lang}.png`) }); }
      assert.ok(await noOverflow(page));
      assert.deepEqual(page.errors, []);
      await page.context().close();
    }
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

  async "one model for everything is shown as shared, and no model as missing"(browser, origin) {
    const NAME = "fdai-t1-only";
    const cap = { name: "t1.narrator", family: NAME, deployment_name: NAME, publisher: "OpenAI", tier: "T1", status: "resolved", invocation: "always" };
    const candidate = { deployment: NAME, family: NAME, publisher: "OpenAI", priority_rank: 1, samples: 0, status: "unmeasured" };
    let only = NAME;
    const page = await open(browser, origin, "/settings/models", {
      "/api/v1/settings/models": (b) => {
        b.data.saved_preferences = null;
        b.data.capabilities = only ? [cap] : [];
        b.data.narrator = { effective: "rust-axum-runtime", candidates: only ? [{ deployment: only, status: "resolved" }] : [] };
        Object.assign(b.data.t2_model_policy, { active_primary: null, active_secondary: null, quorum_ready: false, unused_choices: {}, shared_model: only });
        return b;
      },
      "/api/v1/settings/models/t1-probe": (b) => ({ ...b, bound_deployment: only, candidate_count: only ? 1 : 0, transitions: [], routing: { ...b.routing, selected_deployment: only, candidates: only ? [candidate] : [] } }),
    });
    const status = page.locator("#slT2PairStatus");
    const says = (text) => page.waitForFunction((want) => document.getElementById("slT2PairStatus")?.textContent.includes(want), text);
    await says("심층 분석도 합니다");
    assert.match(await status.innerText(), /다른 공급사 모델은 아직 없습니다/);
    await page.locator("#slT1LatencyTbody", { hasText: NAME }).waitFor();
    assert.doesNotMatch(await page.locator("#slT1LatencyTbody").innerText(), /빠른 모델이 없습니다/);
    const chosen = (id) => page.locator(id).evaluate((s) => s.selectedOptions[0]?.textContent || "");
    assert.match(await chosen("#slNarratorSelect"), /자동/);
    assert.doesNotMatch(await page.locator("#slNarratorSelect").innerText(), /확인 필요/);
    assert.match(await chosen("#slT2Primary"), /채팅 모델과 같음/);
    assert.match(await page.locator("#slModelsFigures").innerText(), /검증할 모델이 없습니다/);
    assert.match(await page.locator("#slModelsCatalogBody").innerText(), /채팅 답변, 심층 분석/);
    if (process.env.PICTURES) await page.screenshot({ path: path.join(process.env.PICTURES, "models-one.png") });
    // Without any model the screen still says what is missing.
    only = null;
    await page.reload();
    await page.locator("#slT1LatencyTbody", { hasText: "빠른 모델이 없습니다" }).waitFor();
    await page.locator("#slModelsFigures", { hasText: "분석 모델이 없습니다" }).waitFor();
    assert.match(await page.locator("#slModelsCatalogBody").innerText(), /연결된 모델이 없습니다/);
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

  async "a picked tool can wait for the person who asks"(browser, origin) {
    const tool = (ask) => ({ name: "search_issues", title: "Search issues", description: "Finds issues", hash: "h1", blocked: null, picked: "ready", ask });
    const connection = (ask) => ({ id: 1, name: "Code", address: "https://tools.example.com/mcp", on: true, has_token: true, ready_tools: 1, history: ask ? [{ what: "tool_ask", tool: "search_issues", by: "Kim", at_ms: 1798800000000 }] : [],
      tools: [tool(ask), { ...tool(false), name: "list_branches", picked: null }, { ...tool(false), name: "issue_write", picked: null, write: true, unsaid: true }, { ...tool(false), name: "delete_file", picked: null, write: true, blocked: "destructive" }], test: { at_ms: 1798800000000, problem: null, server_name: "x", server_version: "1", protocol: "1", skipped: 0 } });
    for (const look of [{ lang: "ko", width: 1440 }, { lang: "en", width: 390 }]) {
      const page = await open(browser, origin, `/settings/integrations?lang=${look.lang}`, {
        "/api/v1/settings/mcp-connections": { connections: [connection(false)], may_change: true, most: 5 },
        "POST /api/v1/settings/mcp-connections/tool": { ok: true, connection: { ...connection(true), tools: [tool(true), { ...tool(false), name: "issue_write", write: true }] } },
        "POST /api/v1/settings/mcp-connections/ask": { ok: true, connection: connection(true) },
      }, { viewport: { width: look.width, height: 1000 }, locale: look.lang === "ko" ? "ko-KR" : "en-US" });
      await page.locator('[role="tab"][data-int-tab="tools"]').click();
      const row = (name) => page.locator(`.sl-mcp-tool[data-tool="${name}"]`);
      assert.equal(await row("list_branches").locator("select").count(), 0, "only a picked tool has a way of use");
      await row("search_issues").locator("select").selectOption({ label: look.lang === "ko" ? "물어보고 사용" : "Ask first" });
      await page.locator("summary", { hasText: look.lang === "ko" ? "바꾼 기록" : "Changes" }).click();
      await page.getByText(look.lang === "ko" ? "search_issues: 물어보고 사용" : "search_issues: ask first").waitFor();
      assert.deepEqual(page.changes.map((c) => c.sent), [{ id: 1, tool: "search_issues", ask: true }]);
      assert.equal(await row("search_issues").locator("select").inputValue(), "true");
      // A tool that writes stands apart, and it has no way of use: a person always confirms it.
      assert.equal(await row("issue_write").isVisible(), false);
      const writing = page.locator("summary", { hasText: look.lang === "ko" ? "쓰기 도구" : "Tools that write" });
      await writing.click();
      if (process.env.PICTURES) await page.screenshot({ path: path.join(process.env.PICTURES, `tool-write-${look.lang}.png`) });
      assert.match(await row("issue_write").innerText(), look.lang === "ko" ? /알려 주지 않습니다/ : /does not say whether it can delete/);
      await row("issue_write").locator("input").check();
      await page.waitForFunction(() => document.querySelector('[data-tool="issue_write"] input')?.checked);
      assert.equal(await row("issue_write").locator("select").count(), 0);
      assert.deepEqual(page.changes.at(-1).sent, { id: 1, tool: "issue_write", hash: "h1", on: true });
      if (process.env.PICTURES) await page.locator("#slMcp-1").screenshot({ path: path.join(process.env.PICTURES, `tool-ask-${look.lang}.png`) });
      assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth));
      assert.deepEqual(page.errors, []);
      await page.context().close();
    }
  },

  async "a known service asks only for its place and a token"(browser, origin) {
    for (const look of [{ lang: "ko", width: 1440 }, { lang: "en", width: 390 }]) {
      const page = await open(browser, origin, `/settings/integrations?lang=${look.lang}`, {
        "/api/v1/settings/mcp-connections": { connections: [], may_change: true, most: 10 },
        "POST /api/v1/settings/mcp-connections": 500,
      }, { viewport: { width: look.width, height: 1000 }, locale: look.lang === "ko" ? "ko-KR" : "en-US" });
      await page.locator('[role="tab"][data-int-tab="tools"]').click();
      const tile = (name) => page.locator(".sl-mcp-add .sl-msgr-tab", { hasText: name });
      await tile("Datadog").click();
      assert.equal(await page.locator("#slMcp-new-address").inputValue(), "https://mcp.datadoghq.com/v1/mcp");
      await page.locator("#slMcp-new-place").selectOption({ label: "AP1" });
      assert.equal(await page.locator("#slMcp-new-address").inputValue(), "https://mcp.ap1.datadoghq.com/v1/mcp");
      if (process.env.PICTURES) await page.screenshot({ path: path.join(process.env.PICTURES, `tool-kit-${look.lang}.png`), fullPage: true });
      assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth));
      if (look.lang === "en") assert.doesNotMatch(await page.locator(".sl-mcp-form").innerText(), /[가-힣]/);
      await page.locator(".sl-mcp-form button", { hasText: look.lang === "ko" ? "취소" : "Cancel" }).click();
      await tile("Dynatrace").click();
      // The whole address is pasted as often as the name.
      await page.locator("#slMcp-new-place").fill("https://abc12345.apps.dynatrace.com/ui");
      assert.match(await page.locator("#slMcp-new-address").inputValue(), /^https:\/\/abc12345\.apps\.dynatrace\.com\/platform-reserved\/mcp-gateway\//);
      await page.locator("#slMcp-new-token").fill("made-up");
      await Promise.all([page.waitForRequest((r) => r.method() === "POST"), page.locator(".sl-mcp-form .cs-btn-accent").first().click()]);
      assert.match(page.changes[0].sent.address, /abc12345\.apps\.dynatrace\.com/);
      assert.equal(page.changes[0].sent.name, "Dynatrace");
      assert.deepEqual(page.errors, []);
      await page.context().close();
    }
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
  await fewAtOnce(Object.entries(SCENARIOS).filter(([name]) => name.includes(only)), async ([name, run]) => {
    try {
      await run(browser, origin);
      console.log(`ok - ${name}`);
    } catch (error) {
      failed += 1;
      console.log(`not ok - ${name}\n    ${String(error.message).split("\n").slice(0, 14).join("\n    ")}`);
    }
  });
  await browser.close();
  server.closeAllConnections();
  server.close();
  process.exit(failed ? 1 : 0);
})();
