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
  const context = await browser.newContext({ viewport });
  const p = await context.newPage();
  p.sent = [];
  p.errors = [];
  p.on("pageerror", (e) => p.errors.push(String(e.message)));
  await p.route((u) => u.pathname.startsWith("/api/"), (route) => {
    const req = route.request();
    const { pathname } = new URL(req.url());
    const send = (status, body) => route.fulfill({ status, contentType: "application/json", body: JSON.stringify(body) });
    const mail = pathname.match(/\/integrations\/graph-mail(\/[a-z-]+)?$/);
    if (mail) {
      const key = `${req.method()} ${mail[1] || ""}`.trim();
      if (req.method() !== "GET") p.sent.push([key, req.postDataJSON()]);
      const [status, body] = fx[key] || [503, {}];
      return send(status, body);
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
  await p.waitForTimeout(300);
  await p.locator(selector).screenshot({ path: path.join(SHOTS, `${name}.png`) });
}
const fits = (p, selector) => p.evaluate((s) => {
  const n = document.querySelector(s);
  return n.scrollWidth <= n.clientWidth + 1 && n.getBoundingClientRect().right <= window.innerWidth + 1;
}, selector);
const URL_CARD = `/settings/integrations${CARD}`;

async function connect(browser, origin) {
  const fx = {
    GET: [200, EMPTY],
    PATCH: [200, { ...READY, persisted: true }],
    "POST /check": [200, { result: "ready_for_test_mail", steps: SIGNED_IN, identity: { object_id: IDENTITY, client_id: APP, tenant_id: TENANT, user_assigned: true }, core: core() }],
    "POST /test-mail": [200, { last_test: { at_utc: "2026-01-01T00:00:00Z", accepted: true, code: null, recipient_masked: "op***@example.com" }, recorded: true }],
  };
  const p = await open(browser, origin, URL_CARD, fx);
  await badge(p, "설정 안 됨");
  check("another tenant is the first choice", (await p.getAttribute("#slGraphMailOther", "aria-pressed")) === "true");
  check("nothing to save or send yet", (await p.isDisabled("#slGraphMailSave")) && (await p.isDisabled("#slGraphMailTest")));
  await p.fill("#slGraphMailSender", SAVED.sender);
  await p.fill("#slGraphMailTenant", TENANT);
  await p.fill("#slGraphMailClient", APP);
  check("an unsaved form cannot send mail", await p.isDisabled("#slGraphMailTest"));
  await p.click("#slGraphMailCheck");
  await said(p, "콘솔과 Core 모두 로그인까지 정상입니다");
  const result = await p.innerText("#slGraphMailResult");
  check("the permission stays unconfirmed after a check", result.includes("확인 필요") && result.includes("시험 메일로 확인"), result);
  await p.click(`${CARD} summary`);
  const setup = await p.innerText("#slGraphMailSetupBody");
  check("setup is filled from the identity and the form", setup.includes(`"subject":"${IDENTITY}"`) && setup.includes(`"name":"fdai-core"`) && setup.includes(`"subject":"${CORE_IDENTITY}"`) && setup.includes("EmailAddresses -eq 'fdai@example.com'") && setup.includes(`az ad sp create --id "${APP}"`), setup);
  await shot(p, "checked-desktop", CARD);
  await p.click("#slGraphMailSave");
  await said(p, "저장했습니다");
  await badge(p, "시험 메일 필요");
  await p.click("#slGraphMailTest");
  await badge(p, "연결됨");
  check("requests carry only what the form shows", JSON.stringify(p.sent) === JSON.stringify([["POST /check", SAVED], ["PATCH", SAVED], ["POST /test-mail", { recipient: "" }]]), JSON.stringify(p.sent));
  await p.fill("#slGraphMailSender", "x$(id)@example.com");
  check("unusual input never reaches a command", !(await p.innerText("#slGraphMailSetupBody")).includes("$(id)"));
  await p.click("#slGraphMailSame");
  check("same tenant hides the app fields", (await p.isHidden("#slGraphMailTenant")) && (await p.isHidden("#slGraphMailClient")));
  check("same tenant grants both identities", (await p.innerText("#slGraphMailSetupBody")).split("New-ServicePrincipal ").length === 3);
  await shot(p, "saved-desktop", CARD);
  check("no page error", !p.errors.some((e) => /graph|mail/i.test(e)), p.errors);
  await p.context().close();
}

async function problems(browser, origin) {
  let p = await open(browser, origin, URL_CARD, {
    GET: [200, READY],
    PATCH: [403, { error: "owner_role_required" }],
    "POST /check": [200, { result: "failed", steps: steps(["passed"], ["failed", "managed_identity_unavailable"], ["skipped"], ["skipped"]), identity: null, core: { availability: "core_unreachable", check: null } }],
    "POST /test-mail": [200, { last_test: { at_utc: "2026-01-01T00:00:00Z", accepted: false, code: "graph_mail_http_status_403:ErrorAccessDenied", recipient_masked: "fd***@example.com" } }],
  });
  await badge(p, "시험 메일 필요");
  await p.click("#slGraphMailCheck");
  await said(p, "연결할 수 없습니다");
  check("a local console explains itself", (await p.innerText("#slGraphMailResult")).includes("로컬에서 실행하는 서비스에는 관리 ID가 없으므로"));
  check("an unchecked Core is not shown as a result", (await p.innerText("#slGraphMailResult")).includes("Core에 연결하지 못해"));
  await shot(p, "failed-desktop", CARD);
  await p.click("#slGraphMailTest");
  await badge(p, "시험 발송 실패");
  check("a refused mail names the permission", (await p.innerText("#slGraphMailMessage")).includes("Exchange 권한"));
  await p.fill("#slGraphMailSender", "other@example.com");
  await p.click("#slGraphMailSave");
  await said(p, "권한이 없습니다");
  check("a refused save keeps the typed value and the buttons", (await p.inputValue("#slGraphMailSender")) === "other@example.com" && (await p.isEnabled("#slGraphMailSave")));
  await p.context().close();

  p = await open(browser, origin, URL_CARD, {});
  await p.waitForSelector(`${CARD} [role=alert]`);
  check("an unreadable setting is not shown as unset", !(await p.innerText("#slGraphMailBadge")).includes("설정 안 됨"));
  await p.context().close();

  p = await open(browser, origin, URL_CARD, {
    GET: [200, READY],
    "POST /check": [200, { result: "ready_for_test_mail", steps: SIGNED_IN, identity: { object_id: IDENTITY, client_id: APP, tenant_id: TENANT }, core: core({ uses_relay: true, has_recipient: false, result: "failed", steps: steps(["passed"], ["passed"], ["failed", "aadsts_700213"], ["skipped"]) }) }],
    lang: "en",
    dark: true,
  }, { width: 390, height: 844 });
  await badge(p, "Test mail needed");
  await p.click("#slGraphMailCheck");
  await said(p, "alert mail (Core) is not confirmed");
  const coreText = await p.innerText("#slGraphMailResult");
  check("Core names its relay, recipient, and sign-in problem", ["FDAI_EMAIL_WEBHOOK_URL", "No address receives alert mail", "federated credential"].every((t) => coreText.includes(t)), coreText);
  await p.click(`${CARD} summary`);
  const en = await p.innerText(CARD);
  check("English card has no Korean", !HANGUL.test(en), en.match(/.{0,20}[\uAC00-\uD7A3].{0,20}/)?.[0]);
  check("card fits a narrow screen", await fits(p, CARD));
  await shot(p, "narrow-dark-en", CARD);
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
  await Promise.all(Object.entries({ connect, problems, banner }).map(([name, run]) => run(browser, origin)
    .catch((e) => failures.push(`${name} stopped: ${e.message.split("\n").slice(0, 2).join(" ")}`))));
  await browser.close();
  server.close();
  console.log(`${passed} passed, ${failures.length} failed`);
  failures.forEach((f) => console.error(`FAIL ${f}`));
  process.exit(failures.length ? 1 : 0);
})();
