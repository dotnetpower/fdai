// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check for the Microsoft 365 mail card in Settings and the mail banner in Reports. It
// assembles the shipped templates and drives headless Chromium through Playwright. APIs are
// fixtures; Rust handlers and Microsoft 365 are not covered.
//
// Run: node console_rs/tests/graph_mail_browser.check.cjs
// Optional: FDAI_GRAPH_MAIL_SHOTS=<dir> writes PNG captures.
// Exit codes: 0 = every assertion passed, 1 = an assertion failed, 2 = needs-infrastructure.
const http = require("node:http");
const fs = require("node:fs");
const path = require("node:path");

const ROOT = path.join(__dirname, "..");
const SHOTS = process.env.FDAI_GRAPH_MAIL_SHOTS || "";
const TENANT = "11111111-2222-3333-4444-555555555555";
const APP = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
const IDENTITY = "99999999-8888-7777-6666-555555555555";
const CORE_IDENTITY = "77777777-8888-7777-6666-555555555555";
const SAVED = { sender: "fdai@example.com", tenant_id: TENANT, client_id: APP };
const EMPTY = { connection: null, mode: null, source: null, settings_error: null, settings_readable: true, last_test: null, db_writes_allowed: true };
const READY = { ...EMPTY, connection: SAVED, mode: "other_tenant", source: "saved" };
const steps = (...s) => ["settings", "identity", "m365_sign_in", "permission"].map((id, i) => ({ id, status: s[i][0], code: s[i][1] || null }));
const SIGNED_IN = steps(["passed"], ["passed"], ["passed"], ["unknown", "confirm_with_test_mail"]);
const core = (extra) => ({ availability: "live", check: { result: "ready_for_test_mail", steps: SIGNED_IN, identity: { object_id: CORE_IDENTITY, client_id: CORE_IDENTITY, tenant_id: TENANT }, uses_relay: false, has_recipient: true, ...extra } });
const HANGUL = /[\uAC00-\uD7A3]/;
const CARD = "#slGraphMailCard";

const INLINE = /<script>([\s\S]*?)<\/script>/g;
function expand(file, base) {
  return fs.readFileSync(file, "utf8").split("\n").map((line) => {
    const m = line.trim().match(/^(?:<!-- @include:\s*(\S+)\s*-->|\/\* @include:\s*(\S+)\s*\*\/)$/);
    return m ? expand(path.join(base, m[1] || m[2]), base) : line;
  }).join("\n");
}
function page(domain) {
  const shell = '<script defer src="/assets/fdai-console-shell.js"></script>';
  return expand(path.join(ROOT, `templates/${domain}.html`), path.join(ROOT, "templates"))
    .replace(shell, `${shell}\n<script defer src="/assets/fdai-console-i18n.js"></script>`);
}
function serve(req, res) {
  const { pathname } = new URL(req.url, "http://harness");
  const send = (type, body) => { res.writeHead(200, { "content-type": type }); res.end(body); };
  const script = pathname.match(/^\/page\/(settings|evidence)\.js$/);
  if (script) return send("application/javascript", [...page(script[1]).matchAll(INLINE)].map((m) => m[1]).join("\n;\n"));
  // Stands in for the Rust route; settings_tests_tail.rs covers what the route itself forwards.
  if (pathname === "/setup/mail-approval") {
    const q = new URL(req.url, "http://harness").searchParams;
    res.writeHead(303, { location: `/settings/integrations?mail_approval=${q.get("admin_consent") === "True" && !q.has("error") ? "done" : "refused"}&mail_state=${q.get("state")}&mail_tenant=${q.get("tenant") || ""}` });
    return res.end();
  }
  const domain = pathname.split("/")[1];
  if (["settings", "evidence"].includes(domain)) {
    return send("text/html; charset=utf-8", page(domain).replace(INLINE, "").replace("</body>", `<script defer src="/page/${domain}.js"></script>\n</body>`));
  }
  const asset = pathname.match(/^\/assets\/([a-z0-9-]+)\.(css|js)$/);
  const file = asset && path.join(ROOT, "assets", asset[2], `${asset[1]}.${asset[2]}`);
  if (file && fs.existsSync(file)) return send(asset[2] === "css" ? "text/css" : "application/javascript", expand(file, path.join(ROOT, "assets")));
  res.writeHead(404);
  return res.end();
}

let passed = 0;
const failures = [];
function check(name, ok, detail) {
  if (ok) passed += 1;
  else failures.push(detail === undefined ? name : `${name}: ${String(detail).slice(0, 400)}`);
}
async function open(browser, origin, url, fx, viewport = { width: 1440, height: 900 }) {
  const context = await browser.newContext({ viewport, locale: "ko-KR" });
  const p = await context.newPage();
  p.sent = [];
  p.errors = [];
  p.on("pageerror", (e) => p.errors.push(String(e.message)));
  await p.route((u) => u.pathname.startsWith("/api/"), (route) => {
    const req = route.request();
    const { pathname } = new URL(req.url());
    const send = (status, body) => route.fulfill({ status, contentType: "application/json", body: JSON.stringify(body) });
    const signIn = pathname.match(/\/integrations\/mail-sign-in(\/[a-z]+)?$/);
    if (signIn) {
      const key = `SIGN-IN ${req.method()} ${signIn[1] || ""}`.trim();
      if (req.method() !== "GET") p.sent.push([key, req.postDataJSON()]);
      const [status, body] = fx[key] || [503, {}];
      return send(status, body);
    }
    const mail = pathname.match(/\/integrations\/graph-mail(\/[a-z-]+)?$/);
    if (mail) {
      const key = `${req.method()} ${mail[1] || ""}`.trim();
      if (req.method() !== "GET") p.sent.push([key, req.postDataJSON()]);
      const [status, body] = fx[key] || [503, {}];
      return send(status, body);
    }
    if (pathname.endsWith("/integrations/alert-mail-preview") && fx.preview) return send(200, fx.preview(new URL(req.url()).searchParams.get("lang"), new URL(req.url()).searchParams.get("kind")));
    if (pathname.endsWith("/settings/integrations") && fx.integrations) {
      if (req.method() === "PATCH") p.sent.push(["PATCH integrations", req.postDataJSON()]);
      return Promise.resolve(fx.settingsAnswer).then(() => send(200, fx.integrations(req.method(), req.method() === "PATCH" ? req.postDataJSON() : null)));
    }
    if (pathname.endsWith("/reports/schedules") && fx.schedules) return send(200, fx.schedules);
    return send(503, {});
  });
  await p.goto(origin + url, { waitUntil: "load" });
  if (fx.dark) await p.evaluate(() => document.documentElement.setAttribute("data-theme", "dark"));
  if (fx.lang) await p.evaluate((l) => window.fdaiV1I18n.setLang(l), fx.lang);
  return p;
}
const badge = (p, text) => p.waitForFunction((t) => document.querySelector("#slGraphMailBadge")?.textContent.includes(t), text, { timeout: 8000 });
const said = (p, text) => p.waitForFunction((t) => document.querySelector("#slGraphMailMessage")?.textContent.includes(t), text, { timeout: 8000 });
async function shot(p, name, selector) {
  if (!SHOTS) return;
  fs.mkdirSync(SHOTS, { recursive: true });
  const size = p.viewportSize();
  await p.setViewportSize({ width: size.width, height: 2600 });
  await p.locator(selector).evaluate((n) => n.scrollIntoView({ block: "center" }));
  await p.waitForTimeout(300);
  await p.locator(selector).screenshot({ path: path.join(SHOTS, `${name}.png`) });
  await p.setViewportSize(size);
}
const fits = (p, selector) => p.evaluate((s) => {
  const n = document.querySelector(s);
  return n.scrollWidth <= n.clientWidth + 1 && n.getBoundingClientRect().right <= window.innerWidth + 1;
}, selector);
const URL_CARD = `/settings/integrations${CARD}`;

const row = (p, n) => p.locator("#slGraphMailResult .mm-list > li").nth(n).innerText();
const identity = { object_id: IDENTITY, client_id: APP, tenant_id: TENANT, user_assigned: true };
const readOnlyText = "이 콘솔은 읽기 전용이라 저장할 수 없습니다";

const M365_APP = "66666666-8888-7777-6666-555555555555";
const SIGNED_IN_CHECK = { result: "ready_for_test_mail", steps: SIGNED_IN, identity, m365_app: { object_id: M365_APP, tenant_id: TENANT }, core: core() };
const NOT_APPROVED = { result: "failed", steps: steps(["passed"], ["passed"], ["failed", "graph_m365_sign_in_failed:aadsts_700016"], ["skipped"]), identity, m365_app: null, core: core() };
const NOT_CONFIGURED = { result: "failed", steps: steps(["failed", "sender_required"], ["passed"], ["skipped"], ["skipped"]), identity, m365_app: null, core: core() };
const step = (p, n) => p.locator("#slGraphMailSteps > li").nth(n);

/** The normal way: the deployment prepared the app, and the administrator approves it at Microsoft. */
async function approve(browser, origin) {
  const fx = {
    GET: [200, { ...EMPTY, prepared_app_id: APP }],
    PATCH: [200, { ...READY, prepared_app_id: APP, persisted: true }],
    "POST /check": [200, NOT_APPROVED],
    "POST /test-mail": [200, { last_test: { at_utc: "2026-01-01T00:00:00Z", accepted: true, code: null, recipient_masked: "op***@example.com" }, recorded: true }],
  };
  const p = await open(browser, origin, URL_CARD, fx);
  await badge(p, "설정 안 됨");
  check("a prepared app needs no command and no typed ID", (await step(p, 0).innerText()).includes("완료") && (await step(p, 0).locator("details").count()) === 0 && (await p.isHidden("#slGraphMailTenant")), await step(p, 0).innerText());
  check("the approval waits for a sender", await p.isDisabled("#slGraphMailApprove"));
  await shot(p, "steps-empty", CARD);
  await p.fill("#slGraphMailSender", SAVED.sender);
  await shot(p, "steps-ready", CARD);
  let asked = "";
  await p.route("https://login.microsoftonline.com/**", (route) => {
    asked = route.request().url();
    const q = new URL(asked).searchParams;
    return route.fulfill({ status: 302, headers: { location: `${q.get("redirect_uri")}?admin_consent=True&tenant=${TENANT}&state=${q.get("state")}&scope=x` } });
  });
  await p.click("#slGraphMailApprove");
  await said(p, "반영되는지 확인하고 있습니다");
  const url = new URL(asked);
  check("the approval goes to the sender's tenant with one harmless permission", url.pathname === "/example.com/v2.0/adminconsent" && url.searchParams.get("client_id") === APP && url.searchParams.get("scope") === "https://graph.microsoft.com/User.Read" && url.searchParams.get("redirect_uri") === `${origin}/setup/mail-approval`, asked);
  check("the answer leaves the address", !/mail_approval|state=/.test(p.url()), p.url());
  check("the sender comes back and the tenant is filled in", (await p.inputValue("#slGraphMailSender")) === SAVED.sender && (await p.inputValue("#slGraphMailTenant")) === TENANT);
  await p.waitForFunction(() => document.querySelector("#slGraphMailSteps")?.textContent.includes("반영 확인 중"), null, { timeout: 8000 });
  check("the button is gone while Microsoft applies the approval", (await p.locator("#slGraphMailApprove").count()) === 0);
  await shot(p, "steps-waiting", CARD);
  check("nothing is saved by the approval itself", !p.sent.some(([key]) => key === "PATCH"));
  fx["POST /check"] = [200, SIGNED_IN_CHECK];
  await p.waitForFunction(() => document.querySelector("#slGraphMailMessage")?.textContent.includes("승인을 확인했습니다"), null, { timeout: 12000 });
  const command = await step(p, 2).innerText();
  check("the mailbox command has no placeholder left", (await step(p, 1).innerText()).includes("승인됨") && command.includes(`-ObjectId "${M365_APP}"`) && command.includes(`-AppId "${APP}"`) && command.includes("EmailAddresses -eq 'fdai@example.com'") && !/<[^>]+>/.test(command), command);
  await shot(p, "steps-approved", CARD);
  await p.click("#slGraphMailConnect");
  await said(p, "연결하고 저장했습니다");
  check("the mailbox step stays until a test mail was accepted", (await p.isHidden("#slGraphMailInputs")) && (await p.isHidden("#slGraphMailActions")) && (await step(p, 2).innerText()).includes(M365_APP));
  await shot(p, "steps-saved", CARD);
  await p.click("#slGraphMailTest");
  await badge(p, "연결됨");
  check("the steps leave once mail works", await p.isHidden("#slGraphMailForm"));
  check("no page error", !p.errors.length, p.errors);
  await p.context().close();
}

/** Answers that must not be used, and the reason when the administrator refuses. */
async function refusals(browser, origin) {
  const fx = { GET: [200, { ...EMPTY, prepared_app_id: APP }], "POST /check": [200, NOT_APPROVED] };
  const answer = (q) => `/setup/mail-approval?${q}`;
  let p = await open(browser, origin, answer(`admin_consent=True&tenant=${TENANT}&state=forged`), fx);
  await said(p, "이 화면에서 시작한 승인이 아니어서");
  check("a forged approval fills in nothing", (await p.inputValue("#slGraphMailTenant")) === "" && p.sent.length === 0 && !p.url().includes("forged"));
  const store = (state) => p.evaluate(([s, app]) => sessionStorage.setItem("fdai-graph-mail-approval", JSON.stringify({ state: s, sender: "fdai@example.com", client_id: app })), [state, APP]);
  await store("s1");
  await p.goto(origin + answer("error=access_denied&error_description=x&admin_consent=True&state=s1"));
  await said(p, "승인되지 않았습니다");
  check("a refusal keeps the sender and asks again", (await p.inputValue("#slGraphMailSender")) === SAVED.sender && (await p.isEnabled("#slGraphMailApprove")));
  fx["POST /check"] = [200, { ...NOT_APPROVED, steps: steps(["passed"], ["passed"], ["failed", "graph_m365_sign_in_failed:aadsts_700213"], ["skipped"]) }];
  await store("s2");
  await p.goto(origin + answer(`admin_consent=True&tenant=${TENANT}&state=s2`));
  await said(p, "아직 연결되지 않았습니다");
  await step(p, 0).locator("summary").click();
  const fixes = await step(p, 0).innerText();
  check("a trust problem is shown on step 1 with its repair", fixes.includes("확인 필요") && fixes.includes(`APP_ID="${APP}"`) && fixes.includes(`"subject":"${IDENTITY}"`) && !fixes.includes('"name":"fdai-core"') && fixes.includes('--query "web.redirectUris[]"'), fixes);
  await p.context().close();
}

/** Without a prepared app: the commands, the typed IDs, and the same-tenant setup. */
async function connect(browser, origin) {
  const fx = {
    GET: [200, EMPTY],
    PATCH: [200, { ...READY, persisted: true }],
    "POST /check": [200, NOT_CONFIGURED],
    "POST /test-mail": [200, { last_test: { at_utc: "2026-01-01T00:00:00Z", accepted: true, code: null, recipient_masked: "op***@example.com" }, recorded: true }],
  };
  const p = await open(browser, origin, URL_CARD, fx);
  await badge(p, "설정 안 됨");
  check("another tenant is the first choice", await p.isChecked("#slGraphMailOther"));
  check("an empty form has nothing to run, and no test mail yet", (await p.isDisabled("#slGraphMailConnect")) && (await p.isHidden("#slGraphMailTestArea")));
  await step(p, 0).locator("summary").click();
  await p.waitForFunction((id) => document.querySelector("#slGraphMailSteps")?.textContent.includes(id), CORE_IDENTITY, { timeout: 8000 });
  const create = await step(p, 0).innerText();
  check("the command is filled from the identities and stays open", create.includes(`"subject":"${IDENTITY}"`) && create.includes('"name":"fdai-core"') && create.includes(`--web-redirect-uris "${origin}/setup/mail-approval"`), create);
  await shot(p, "steps-commands", CARD);
  await p.fill("#slGraphMailSender", SAVED.sender);
  await p.click("#slGraphMailManualTitle");
  await p.fill("#slGraphMailTenant", TENANT);
  await p.fill("#slGraphMailClient", APP);
  await step(p, 1).locator("summary").click();
  check("the approval has a command too", (await step(p, 1).innerText()).includes(`az ad sp create --id "${APP}"`));
  await p.uncheck("#slGraphMailOther");
  check("same tenant hides the app fields", (await p.isHidden("#slGraphMailTenant")) && (await p.isHidden("#slGraphMailClient")));
  const same = await p.innerText("#slGraphMailSteps");
  check("same tenant grants both identities", same.split("New-ServicePrincipal ").length === 3 && same.includes(IDENTITY) && same.includes(CORE_IDENTITY), same);
  await p.fill("#slGraphMailSender", "x$(id)@example.com");
  check("unusual input never reaches a command", !(await p.innerText("#slGraphMailSteps")).includes("$(id)"));
  await p.check("#slGraphMailOther");
  await p.fill("#slGraphMailSender", SAVED.sender);
  fx["POST /check"] = [200, SIGNED_IN_CHECK];
  await p.click("#slGraphMailConnect");
  await said(p, "연결하고 저장했습니다");
  await badge(p, "시험 메일 필요");
  check("a saved connection closes the inputs", await p.isHidden("#slGraphMailInputs"));
  check("the saved sender is shown", (await p.innerText("#slGraphMailSummary")).includes(SAVED.sender));
  check("focus stays in the card", await p.evaluate(() => document.activeElement?.id === "slGraphMailEdit"));
  check("the permission stays unconfirmed after a check", (await row(p, 0)).includes("시험 메일 필요") && (await row(p, 1)).includes("로그인 정상"), await row(p, 0));
  await p.click("#slGraphMailTest");
  await badge(p, "연결됨");
  check("an accepted mail is confirmed", (await row(p, 0)).includes("발송 확인됨"), await row(p, 0));
  await shot(p, "tested-desktop", CARD);
  const blank = { sender: "", tenant_id: "", client_id: "" };
  check("requests carry only what the form shows", JSON.stringify(p.sent) === JSON.stringify([["POST /check", blank], ["POST /check", SAVED], ["PATCH", SAVED], ["POST /test-mail", { recipient: "", transport: "graph_mail" }]]), JSON.stringify(p.sent));
  await p.click("#slGraphMailEdit");
  check("changing opens the saved values", (await p.inputValue("#slGraphMailTenant")) === TENANT && (await p.isHidden("#slGraphMailTestArea")));
  await p.fill("#slGraphMailSender", "other@example.com");
  check("an old result is not shown beside new values", (await p.innerText("#slGraphMailResult")) === "" && !(await p.innerText("#slGraphMailSteps")).includes(M365_APP));
  await p.click("#slGraphMailCancel");
  check("cancel restores the saved values", (await p.inputValue("#slGraphMailSender")) === SAVED.sender && (await p.isVisible("#slGraphMailSummary")));
  check("no page error", !p.errors.some((e) => /graph|mail/i.test(e)), p.errors);
  await p.context().close();
}

async function problems(browser, origin) {
  let p = await open(browser, origin, URL_CARD, {
    GET: [200, READY],
    PATCH: [403, { error: "owner_role_required" }],
    "POST /check": [200, { result: "failed", steps: steps(["passed"], ["failed", "managed_identity_unavailable"], ["skipped"], ["skipped"]), identity: null, core: { availability: "core_refused", check: null } }],
    "POST /test-mail": [200, { last_test: { at_utc: "2026-01-01T00:00:00Z", accepted: false, code: "graph_mail_http_status_403:ErrorAccessDenied", recipient_masked: "fd***@example.com" } }],
  });
  await badge(p, "시험 메일 필요");
  check("nothing is claimed before a check", (await row(p, 1)).includes("점검 안 함"));
  await p.click("#slGraphMailTest");
  await badge(p, "시험 발송 실패");
  check("a refused mail names the permission and keeps the steps", (await row(p, 0)).includes("Exchange 권한") && (await p.isVisible("#slGraphMailSteps")), await row(p, 0));
  await p.click("#slGraphMailRecheck");
  await p.waitForFunction(() => document.querySelector("#slGraphMailResult")?.textContent.includes("관리 ID가 없으므로"), null, { timeout: 8000 });
  check("a Core that refused is not shown as a failure", (await row(p, 1)).includes("확인 못 함") && (await row(p, 1)).includes("같은 버전"), await row(p, 1));
  await p.click("#slGraphMailEdit");
  await p.fill("#slGraphMailSender", "other@example.com");
  check("saving without a check is not offered first", await p.isHidden("#slGraphMailForce"));
  await p.click("#slGraphMailConnect");
  await said(p, "저장하지 않았습니다");
  check("a failed check saves nothing", !p.sent.some(([key]) => key === "PATCH"));
  await shot(p, "failed-desktop", CARD);
  await p.click("#slGraphMailForce");
  await said(p, "권한이 없습니다");
  check("a refused save keeps the typed value and the buttons", (await p.inputValue("#slGraphMailSender")) === "other@example.com" && (await p.isEnabled("#slGraphMailConnect")));
  await p.context().close();

  p = await open(browser, origin, URL_CARD, {});
  await p.waitForSelector("#slGraphMailStatus [role=alert]");
  check("an unreadable setting is not shown as unset", !(await p.innerText("#slGraphMailBadge")).includes("설정 안 됨") && (await p.isHidden("#slGraphMailForm")));
  await p.context().close();

  p = await open(browser, origin, URL_CARD, {
    GET: [200, { ...EMPTY, db_writes_allowed: false }],
    "POST /check": [200, { result: "failed", steps: steps(["failed", "invalid_tenant_id"], ["passed"], ["skipped"], ["skipped"]), identity, core: core({ result: "failed", steps: steps(["failed", "sender_required"], ["passed"], ["skipped"], ["skipped"]) }) }],
  });
  await badge(p, "설정 안 됨");
  await p.fill("#slGraphMailSender", SAVED.sender);
  await p.click("#slGraphMailManualTitle");
  await p.fill("#slGraphMailTenant", "nope");
  check("a read-only console says so and only checks", (await p.innerText(CARD)).includes(readOnlyText) && (await p.innerText("#slGraphMailConnect")) === "연결 점검");
  await p.click("#slGraphMailConnect");
  await said(p, "연결되지 않았습니다");
  check("a mistyped value names the field once", (await p.innerText("#slGraphMailResult")).trim() === "Microsoft 365 테넌트 ID는 GUID 형식이어야 합니다.", await p.innerText("#slGraphMailResult"));
  await p.context().close();

  p = await open(browser, origin, URL_CARD, {
    GET: [200, READY],
    "POST /check": [200, { result: "ready_for_test_mail", steps: SIGNED_IN, identity, core: core({ uses_relay: true, has_recipient: false, result: "failed", steps: steps(["passed"], ["passed"], ["failed", "aadsts_700213"], ["skipped"]) }) }],
    lang: "en",
    dark: true,
  }, { width: 390, height: 844 });
  await badge(p, "Test mail needed");
  await p.click("#slGraphMailRecheck");
  await p.waitForSelector("#slGraphMailResult details");
  const coreText = await row(p, 1);
  check("Core names its relay, recipient, and sign-in problem", ["FDAI_EMAIL_WEBHOOK_URL", "No address receives alert mail", "federated credential"].every((t) => coreText.includes(t)), coreText);
  const trust = await step(p, 0).innerText();
  check("a Core that the app does not trust is shown on step 1", trust.includes("Needs attention") && trust.includes("identity of Core"), trust);
  await p.click("#slGraphMailResult summary");
  let en = await p.innerText(CARD);
  await p.click("#slGraphMailEdit");
  await p.locator("#slGraphMailSteps summary").first().click();
  en += await p.innerText(CARD);
  check("English card has no Korean", !HANGUL.test(en), en.match(/.{0,20}[\uAC00-\uD7A3].{0,20}/)?.[0]);
  check("card fits a narrow screen", await fits(p, CARD));
  await shot(p, "narrow-dark-en-form", CARD);
  await p.click("#slGraphMailCancel");
  await shot(p, "narrow-dark-en", CARD);
  await p.context().close();
}

const ACCOUNT = { sender: "fdai@example.com", tenant_id: TENANT };
const NOT_CHOSEN = { prepared: true, account: null, transport: null, in_use: false, settings_error: null, settings_readable: true, last_test: null, db_writes_allowed: true };
const CHOSEN = { ...NOT_CHOSEN, account: ACCOUNT, transport: "mail_sign_in", in_use: true };
const live = (account) => ({ live_error: null, live: account ? { connected: true, account, tenant_id: TENANT, code: null } : { connected: false, account: null, tenant_id: null, code: "Unauthenticated" } });
const signInSaid = (p, text) => p.waitForFunction((t) => document.querySelector("#slMailSignInMessage")?.textContent.includes(t), text, { timeout: 12000 });
const signInBadge = (p, text) => p.waitForFunction((t) => document.querySelector("#slMailSignInBadge")?.textContent.includes(t), text, { timeout: 8000 });

/** The simple way: read the warning, sign in at Microsoft, confirm the account, send a test mail. */
async function signIn(browser, origin) {
  const consent = "https://logic-apis-koreacentral-001.consent.azure-apim.net/login?data=x";
  const fx = {
    GET: [200, { ...EMPTY, in_use: false }],
    "SIGN-IN GET": [200, NOT_CHOSEN],
    "SIGN-IN GET /live": [200, live(null)],
    "SIGN-IN POST /link": [200, { url: consent, requested_by: identity }],
    "SIGN-IN PATCH": [200, { ...CHOSEN, persisted: true }],
    "SIGN-IN POST /check": [200, { result: "ready_for_test_mail", steps: [{ id: "logic_app", status: "passed" }, { id: "account", status: "passed" }], core: { availability: "live", check: { result: "ready_for_test_mail", steps: [{ id: "logic_app", status: "passed" }], uses_relay: false, has_recipient: true } } }],
    "POST /test-mail": [200, { last_test: { at_utc: "2026-01-01T00:00:00Z", accepted: true, code: null, recipient_masked: "fd***@example.com" }, recorded: true }],
  };
  const p = await open(browser, origin, URL_CARD, fx);
  await signInBadge(p, "로그인 필요");
  await p.waitForSelector("#slMailSignInStart:visible");
  check("the prepared sign-in is the first choice", (await p.isChecked("#slMailMethodSignIn")) && (await p.isHidden("#slGraphMailBody")) && (await p.isHidden("#slGraphMailBadge")));
  const guide = await p.innerText("#slMailSignInGuide");
  check("the red warning is explained before the button", guide.includes("different organization") && guide.includes("I have verified this request") && guide.includes("허용하지 마세요"), guide);
  check("nothing can be confirmed or sent yet", (await p.isHidden("#slMailSignInConfirm")) && (await p.isHidden("#slMailSignInTestArea")));
  await shot(p, "signin-guide", CARD);
  let asked = "";
  await p.route("https://*.consent.azure-apim.net/**", (route) => {
    asked = route.request().url();
    fx["SIGN-IN GET /live"] = [200, live("FDAI@example.com")];
    return route.fulfill({ status: 302, headers: { location: `${origin}/setup/mail-approval` } });
  });
  await p.click("#slMailSignInStart");
  await signInSaid(p, "이 계정으로 보내기");
  check("the button opens Microsoft's page and comes back to the card", asked === consent && new URL(p.url()).pathname === "/settings/integrations" && !p.url().includes("mail_approval=done"), p.url());
  check("the sign-in alone saves nothing", !p.sent.some(([key]) => key.includes("PATCH")));
  await signInBadge(p, "계정 확인 필요");
  check("the signed-in account is shown", (await p.innerText("#slMailSignInAccount")) === "FDAI@example.com" && (await p.isHidden("#slMailSignInGuide")));
  await shot(p, "signin-confirm", CARD);
  await p.click("#slMailSignInConfirm");
  await signInSaid(p, "이 계정으로 메일을 보냅니다");
  await signInBadge(p, "시험 메일 필요");
  check("the choice shows what is in use", (await p.isVisible("#slMailMethodSignInInUse")) && (await p.isHidden("#slMailMethodGraphInUse")));
  check("focus moves to the test mail", await p.evaluate(() => document.activeElement?.id === "slMailSignInTest"));
  await p.click("#slMailSignInTest");
  await signInBadge(p, "연결됨");
  await p.click("#slMailSignInRecheck");
  await p.waitForFunction(() => document.querySelectorAll("#slMailSignInResult .mm-list > li")[1]?.textContent.includes("로그인 정상"), null, { timeout: 8000 });
  await shot(p, "signin-done", CARD);
  check("requests carry only the confirmed account", JSON.stringify(p.sent) === JSON.stringify([["SIGN-IN POST /link", {}], ["SIGN-IN PATCH", { account: "FDAI@example.com" }], ["POST /test-mail", { recipient: "", transport: "mail_sign_in" }], ["SIGN-IN POST /check", {}]]), JSON.stringify(p.sent));
  await p.click("#slMailSignInChange");
  check("another account sees the warning again", (await p.isVisible("#slMailSignInGuide")) && (await p.innerText("#slMailSignInGuide")).includes("즉시 새 계정"));
  await p.click("#slMailSignInCancel");
  p.on("dialog", (d) => d.accept());
  fx["SIGN-IN PATCH"] = [200, { ...NOT_CHOSEN, persisted: true }];
  await p.click("#slMailSignInRemove");
  await signInSaid(p, "사용을 중지했습니다");
  check("stopping is one saved change", JSON.stringify(p.sent.at(-1)) === JSON.stringify(["SIGN-IN PATCH", { remove: true }]));
  check("no page error", !p.errors.some((e) => /graph|mail/i.test(e)), p.errors);
  await p.context().close();
}

async function signInProblems(browser, origin) {
  // Graph is saved, but the signed-in account sends the mail, and that account changed in Azure.
  let fx = { GET: [200, { ...READY, in_use: false }], PATCH: [200, { ...READY, in_use: true, persisted: true }], "POST /check": [200, SIGNED_IN_CHECK], "SIGN-IN GET": [200, CHOSEN], "SIGN-IN GET /live": [200, live("other@example.com")] };
  let p = await open(browser, origin, URL_CARD, fx);
  await signInBadge(p, "계정이 바뀜");
  check("a changed account is named and must be confirmed", (await p.innerText("#slMailSignInStatus")).includes(ACCOUNT.sender) && (await p.innerText("#slMailSignInAccount")) === "other@example.com" && (await p.isVisible("#slMailSignInConfirm")) && (await p.isHidden("#slMailSignInTestArea")));
  await shot(p, "signin-changed", CARD);
  await p.click("label:has(#slMailMethodGraph)");
  await badge(p, "사용 안 함");
  check("the other connection cannot send while it waits", (await p.isHidden("#slGraphMailTestArea")) && (await p.innerText("#slGraphMailStatus")).includes("로그인한 발신 계정"));
  await shot(p, "graph-idle", CARD);
  await p.click("#slGraphMailEdit");
  fx["SIGN-IN GET"] = [200, { ...NOT_CHOSEN, transport: "graph_mail" }];
  await p.click("#slGraphMailConnect");
  await said(p, "연결하고 저장했습니다");
  await p.waitForSelector("#slMailMethodGraphInUse:visible");
  check("saving the same values again switches back", p.sent.some(([key]) => key === "PATCH") && (await p.isHidden("#slMailMethodSignInInUse")));
  await p.context().close();

  p = await open(browser, origin, URL_CARD, { GET: [200, EMPTY], "SIGN-IN GET": [200, { ...NOT_CHOSEN, prepared: false }] });
  await badge(p, "설정 안 됨");
  await p.click("label:has(#slMailMethodSignIn)");
  await signInBadge(p, "준비 안 됨");
  check("without a Logic App the card names the update", (await p.innerText("#slMailSignInStatus")).includes("FDAI를 업데이트") && (await p.isHidden("#slMailSignInStart")));
  await p.context().close();

  fx = { GET: [200, EMPTY], "SIGN-IN GET": [200, NOT_CHOSEN], "SIGN-IN GET /live": [200, live(null)], "SIGN-IN POST /link": [403, { error: "owner_role_required" }], lang: "en", dark: true };
  p = await open(browser, origin, URL_CARD, fx, { width: 390, height: 844 });
  await p.waitForSelector("#slMailSignInStart:visible");
  await p.click("#slMailSignInStart");
  await signInSaid(p, "not allowed");
  check("a refused start keeps the button", await p.isEnabled("#slMailSignInStart"));
  const en = await p.innerText(CARD);
  check("English sign-in has no Korean", !HANGUL.test(en), en.match(/.{0,20}[\uAC00-\uD7A3].{0,20}/)?.[0]);
  check("the sign-in fits a narrow screen", await fits(p, CARD));
  await shot(p, "signin-narrow-dark-en", CARD);
  await p.context().close();

  p = await open(browser, origin, "/evidence/reports", { schedules: { mail_transport: { active_transport: "mail_sign_in", configured: true }, items: [], recent_runs: [] } });
  await p.waitForFunction(() => document.querySelector("#evRepSchedTransportBadge")?.textContent.includes("Microsoft 365 메일로 발송"), null, { timeout: 8000 });
  await p.context().close();
}

/** The alert mail as the server renders it. The template itself is tested in Rust. */
async function alertMail(browser, origin) {
  const file = process.env.FDAI_ALERT_MAIL_HTML;
  let base = null;
  let release;
  const settingsAnswer = new Promise((resolve) => { release = resolve; });
  const saved = { email_mode: "custom", custom_email: "ops@example.com", email_lang: "ko" };
  const fx = {
    settingsAnswer,
    preview: (lang, kind) => ({
      kind, source: kind === "digest" ? "recent_alerts" : "newest_alert", lang, link_base: base,
      recent_counts: { critical: 2, high: 302, low: 9 }, recipient_from_env: false,
      subject: kind === "digest" ? "[FDAI 모음] 새 알림 302건" : lang === "en" ? "[FDAI High] Example" : "[FDAI 높음] 예시",
      text: "plain <b>text</b>",
      html: file ? fs.readFileSync(`${file}.${kind === "digest" ? "digest." : ""}${lang}.html`, "utf8") : `<!doctype html><html><body style="margin:0"><div style="height:700px">${lang}<script>parent.hacked = 1</script></div></body></html>`,
    }),
    integrations: (method, body) => {
      if (method !== "PATCH") return { measurement_status: "measured", db_writes_allowed: true, data: { preferences: { values: saved } } };
      base = origin;
      return { persisted: true, data: { ...saved, ...body } };
    },
  };
  const BOX = "#slAlertMailCard";
  const subject = (p, text) => p.waitForFunction((t) => document.querySelector("#slEmailPreviewSubject")?.textContent.includes(t), text, { timeout: 8000 });
  let p = await open(browser, origin, "/settings/integrations?tab=mail", fx);
  await subject(p, "높음");
  await p.waitForFunction(() => Number(document.querySelector("#slEmailPreviewFrame").height) >= 300 && document.querySelector("#slEmailPreviewFrame").contentDocument.body.childElementCount > 0, null, { timeout: 8000 });
  check("nothing can be saved before the saved recipient is known", (await p.isDisabled("#slEmailOriginSave")) && (await p.isDisabled("#slEmailLang")));
  release();
  await p.waitForFunction(() => !document.querySelector("#slEmailOriginSave").disabled, null, { timeout: 8000 });
  check("the mail is shown whole", await p.evaluate(() => { const f = document.querySelector("#slEmailPreviewFrame"); return f.contentDocument.documentElement.scrollHeight <= f.clientHeight + 1; }));
  check("the mail runs no script", !(await p.evaluate(() => window.hacked)));
  check("a missing Console address is explained", (await p.innerText("#slEmailOrigin")).includes("이 콘솔 주소 저장"));
  await shot(p, "alert-mail-no-address", BOX);
  await p.click("#slEmailOriginSave");
  await p.waitForFunction(() => document.querySelector("#slEmailOrigin").hidden, null, { timeout: 8000 });
  const kept = p.sent.find(([key]) => key === "PATCH integrations")?.[1];
  check("saving the address leaves the recipient alone", JSON.stringify(kept) === '{"email_lang":"ko"}', JSON.stringify(kept));
  await shot(p, "alert-mail", BOX);
  await p.selectOption("#slEmailLang", "en");
  await subject(p, "High");
  for (let i = 0; i < 40 && p.sent.at(-1)[1].email_lang !== "en"; i += 1) await p.waitForTimeout(100);
  check("the language is saved by itself", JSON.stringify(p.sent.at(-1)[1]) === '{"email_lang":"en"}', JSON.stringify(p.sent.at(-1)));
  await p.click('[data-email-preview-mode="text"]');
  check("plain text is shown as text", (await p.innerText("#slEmailPreviewPlain")) === "plain <b>text</b>" && (await p.isHidden("#slEmailPreviewFrame")));
  check("no page error", !p.errors.length, p.errors);
  await p.context().close();

  p = await open(browser, origin, "/settings/integrations?tab=mail", { ...fx, dark: true, lang: "en" }, { width: 390, height: 844 });
  await subject(p, "높음");
  const en = await p.innerText("#slEmailPreviewNote");
  check("the screen language does not change the mail language", !HANGUL.test(en) && (await p.inputValue("#slEmailLang")) === "ko", en);
  check("the preview fits a narrow screen", await fits(p, ".am-preview"));
  await shot(p, "alert-mail-narrow-dark-en", BOX);
  await p.context().close();

  p = await open(browser, origin, "/settings/integrations?tab=mail", {});
  await p.waitForFunction(() => document.querySelector("#slEmailPreviewNote")?.textContent.includes("불러오지 못했습니다"), null, { timeout: 8000 });
  check("a failed preview shows no mail", await p.isHidden("#slEmailPreviewBox"));
  await p.context().close();
}

/** Which alerts leave by mail, chosen per severity. */
async function mailLevels(browser, origin) {
  const file = process.env.FDAI_ALERT_MAIL_HTML;
  const BOX = "#slMailLevelsCard";
  const make = (values, more = {}) => {
    let saved = values;
    return {
      preview: (lang, kind) => ({
        kind, source: "example", lang, link_base: origin, recent_counts: { critical: 2, high: 302, low: 9 }, recipient_from_env: false,
        subject: `mail ${kind}`, text: "", html: file ? fs.readFileSync(`${file}.${kind === "digest" ? "digest." : ""}${lang}.html`, "utf8") : "<p>mail</p>", ...more,
      }),
      integrations: (method, body) => {
        if (method !== "PATCH") return { measurement_status: "measured", db_writes_allowed: true, data: { preferences: { values: saved } } };
        saved = { ...saved, ...body, email_levels: { ...saved.email_levels, ...body.email_levels } };
        return { persisted: true, data: saved };
      },
    };
  };
  const ready = (p) => p.waitForFunction(() => !document.querySelector("#slMailLevels").disabled && document.querySelector("#slMailLevelsSummary").textContent, null, { timeout: 8000 });
  const pick = (p, level, timing) => p.click(`[data-mail-level="${level}"] input[value="${timing}"]`);
  const chosen = (p) => p.evaluate(() => [...document.querySelectorAll("#slMailLevels input:checked")].map((r) => r.value).join());
  const lastSave = async (p, test) => {
    for (let i = 0; i < 40; i += 1) {
      const body = p.sent.filter(([key]) => key === "PATCH integrations").at(-1)?.[1];
      if (body && test(body)) return body;
      await p.waitForTimeout(100);
    }
    return p.sent.at(-1)?.[1];
  };

  const mine = { email_mode: "custom", custom_email: "ops@example.com", email_lang: "ko" };
  let p = await open(browser, origin, "/settings/integrations?tab=mail", make(mine));
  await ready(p);
  check("levels: the defaults are shown", (await chosen(p)) === "now,digest,off,off", await chosen(p));
  const text = await p.innerText(BOX);
  check("levels: the cost of a choice is shown", text.includes("최근 24시간 302건") && text.includes("바로 보내는 메일 약 2통, 모음 메일 최대 24통"), text);
  check("levels: no warning with a recipient", await p.isHidden("#slMailLevelsWarn"));
  await shot(p, "mail-levels", BOX);
  await pick(p, "high", "now");
  let body = await lastSave(p, (b) => b.email_levels?.high === "now");
  check("levels: a choice is saved by itself and nothing else with it", JSON.stringify(body) === '{"email_levels":{"high":"now"}}', JSON.stringify(body));
  check("levels: the period hides without a digest", await p.isHidden("#slMailDigestPeriod"));
  await p.focus('[data-mail-level="low"] input:checked');
  await p.keyboard.press("ArrowLeft");
  check("levels: the keyboard changes a choice", (await chosen(p)) === "now,now,off,digest", await chosen(p));
  await p.selectOption("#slMailDigestHours", "4");
  body = await lastSave(p, (b) => b.email_digest_hours === 4);
  check("levels: the period is saved", body?.email_digest_hours === 4 && !("custom_email" in body), JSON.stringify(body));
  check("levels: the summary follows", (await p.innerText("#slMailLevelsSummary")).includes("약 304통, 모음 메일 최대 6통"), await p.innerText("#slMailLevelsSummary"));
  await pick(p, "low", "off");
  await pick(p, "high", "off");
  await pick(p, "critical", "off");
  check("levels: no mail at all is said plainly", (await p.innerText("#slMailLevelsSummary")).includes("보내지 않습니다"));
  await p.click('[data-mail-kind="digest"]');
  await p.waitForFunction(() => document.querySelector("#slEmailPreviewSubject").textContent === "mail digest", null, { timeout: 8000 });
  await p.waitForTimeout(300);
  await shot(p, "mail-digest-preview", "#slAlertMailCard");
  check("levels: no page error", !p.errors.length, p.errors);
  await p.context().close();

  p = await open(browser, origin, "/settings/integrations?tab=status", make({ ...mine, daily_summary_hour: "0" }));
  const CARD = "#slDailySummaryCard";
  await p.waitForFunction(() => !document.querySelector("#slDailySummaryHour").disabled, null, { timeout: 8000 });
  const hours = await p.$$eval("#slDailySummaryHour option", (all) => all.map((o) => o.textContent));
  check("summary: every hour and off can be chosen, in order", hours.length === 25 && hours[1] === "00:00" && hours[24] === "23:00" && hours[0] === "보내지 않음", hours.join());
  const label = await p.evaluate(() => { const at = new Date(Date.UTC(2027, 0, 1, 0)); return `${String(at.getHours()).padStart(2, "0")}:00`; });
  check("summary: the saved hour is shown in local time", (await p.$eval("#slDailySummaryHour", (s) => s.selectedOptions[0].textContent)) === label, label);
  await shot(p, "daily-summary", CARD);
  await p.selectOption("#slDailySummaryHour", "off");
  body = await lastSave(p, (b) => b.daily_summary_hour === "off");
  check("summary: switching it off is saved by itself", JSON.stringify(body) === '{"daily_summary_hour":"off"}', JSON.stringify(body));
  await p.selectOption("#slDailySummaryHour", "23");
  body = await lastSave(p, (b) => b.daily_summary_hour === "23");
  check("summary: another hour is saved", body?.daily_summary_hour === "23", JSON.stringify(body));
  check("summary: no page error", !p.errors.length, p.errors);
  await p.context().close();
  p = await open(browser, origin, "/settings/integrations?tab=status", { ...make({ ...mine, daily_summary_hour: "off" }), dark: true, lang: "en" }, { width: 390, height: 844 });
  await p.waitForFunction(() => !document.querySelector("#slDailySummaryHour").disabled, null, { timeout: 8000 });
  check("summary: off is shown", (await p.inputValue("#slDailySummaryHour")) === "off");
  const words = await p.innerText(CARD);
  check("summary: English has no Korean", !HANGUL.test(words), words);
  check("summary: the card fits a narrow screen", await fits(p, CARD));
  await shot(p, "daily-summary-narrow-dark-en", CARD);
  await p.context().close();

  const kept = { email_mode: "login", email_lang: "ko", email_levels: { critical: "digest", high: "off", medium: "off", low: "now" }, email_digest_hours: 24 };
  p = await open(browser, origin, "/settings/integrations?tab=mail", { ...make(kept), dark: true, lang: "en" }, { width: 390, height: 844 });
  await ready(p);
  check("levels: saved choices are shown", (await chosen(p)) === "digest,off,off,now" && (await p.inputValue("#slMailDigestHours")) === "24", await chosen(p));
  const en = await p.innerText(BOX);
  check("levels: English has no Korean", !HANGUL.test(en), en);
  check("levels: a missing recipient is explained", (await p.innerText("#slMailLevelsWarn")).includes("No alert mail is sent yet"));
  check("levels: the card fits a narrow screen", await fits(p, BOX));
  await shot(p, "mail-levels-narrow-dark-en", BOX);
  await p.context().close();

  p = await open(browser, origin, "/settings/integrations?tab=mail", make({ email_mode: "login" }, { recipient_from_env: true }));
  await ready(p);
  check("levels: a recipient of the deployment is enough", await p.isHidden("#slMailLevelsWarn"));
  await p.route("**/api/v1/settings/integrations", (route) => route.fulfill({ status: 503, contentType: "application/json", body: "{}" }));
  await pick(p, "low", "now");
  await p.waitForSelector(".sl-recovery-banner", { timeout: 8000 });
  check("levels: a failed save offers another try", (await p.innerText(".sl-recovery-banner")).includes("다시 시도") && !p.errors.length, p.errors);
  await p.context().close();
}

async function banner(browser, origin) {
  const schedules = (mail) => ({ mail_transport: mail, items: [], recent_runs: [] });
  for (const [name, mail, text, hidden] of [
    ["unset", { active_transport: "unconfigured", configured: false }, "메일 발송 설정 안 됨", false],
    ["broken", { active_transport: "graph_mail", configured: false }, "Microsoft 365 메일 설정 오류", false],
    ["ready", { active_transport: "graph_mail", configured: true, sender_masked: "fd***@example.com" }, "Microsoft 365 메일로 발송", true],
  ]) {
    const p = await open(browser, origin, "/evidence/reports", { schedules: schedules(mail) });
    await p.waitForFunction((t) => document.querySelector("#evRepSchedTransportBadge")?.textContent.includes(t), text, { timeout: 8000 });
    check(`${name}: banner`, (await p.evaluate(() => document.querySelector("#evRepSchedAcsBanner").hidden)) === hidden);
    check(`${name}: link opens the card`, (await p.getAttribute("#evRepSchedMailSettingsLink", "href")) === URL_CARD);
    if (name === "unset") {
      await p.evaluate(() => { document.querySelector("#evRepScheduleSection").hidden = false; });
      await shot(p, "banner-unset", "#evRepSchedAcsBanner");
    }
    await p.context().close();
  }
}

(async () => {
  let playwright;
  try {
    playwright = require(path.join(ROOT, "../console/node_modules/playwright"));
  } catch (_e) {
    try {
      playwright = require("playwright");
    } catch (_e2) {
      console.error("needs-infrastructure: playwright is not installed");
      process.exit(2);
    }
  }
  const server = http.createServer(serve);
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  const origin = `http://127.0.0.1:${server.address().port}`;
  let browser;
  try {
    browser = await playwright.chromium.launch();
  } catch (e) {
    console.error(`needs-infrastructure: ${e.message.split("\n")[0]}`);
    process.exit(2);
  }
  await Promise.all(Object.entries({ approve, refusals, connect, problems, signIn, signInProblems, alertMail, mailLevels, banner }).map(([name, run]) => run(browser, origin)
    .catch((e) => failures.push(`${name} stopped: ${e.message.split("\n").slice(0, 2).join(" ")}`))));
  await browser.close();
  server.close();
  console.log(`${passed} passed, ${failures.length} failed`);
  failures.forEach((f) => console.error(`FAIL ${f}`));
  process.exit(failures.length ? 1 : 0);
})();
