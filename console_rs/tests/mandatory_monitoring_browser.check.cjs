// Real-browser check for mandatory monitoring in Operations, Rules and Settings. It assembles the
// shipped templates, serves them with the shipped CSS and shell from a loopback-only server, and
// drives headless Chromium through Playwright. APIs are fixtures; Rust handlers are not covered.
//
// Run: node console_rs/tests/mandatory_monitoring_browser.check.cjs
// Optional: FDAI_MANDATORY_SHOTS=<dir> writes PNG captures.
// Exit codes: 0 = every assertion passed, 1 = an assertion failed, 2 = needs-infrastructure.
const http = require("node:http");
const fs = require("node:fs");
const path = require("node:path");

const ROOT = path.join(__dirname, "..");
const SHOTS = process.env.FDAI_MANDATORY_SHOTS || "";
/** Only the fields the definitions API returns, so the page cannot rely on others. */
const API_FIELDS = [
  "id", "section", "tier", "title_en", "title_ko", "priority", "azure_operations", "data_sources",
  "criteria_ko", "rollout_mode", "mitre_techniques", "existing_det_refs",
];
const DETECTORS = JSON.parse(fs.readFileSync(path.join(ROOT, "../rule-catalog/subscription-security/extended-148-detectors.json"), "utf8")).detectors;
const detections = (c) => c.existing_det_refs.map((id) => DETECTORS.find((d) => d.id === id)).filter(Boolean)
  .map(({ id, rule_id, title_en, title_ko }) => ({ id, rule_id, title_en, title_ko }));
const CATALOG = JSON.parse(fs.readFileSync(path.join(ROOT, "../rule-catalog/subscription-security/mandatory-controls.json"), "utf8")).controls
  .map((c) => ({ ...Object.fromEntries(API_FIELDS.map((k) => [k, c[k]])), criteria_en: "English criteria", detections: detections(c) }));
const EVIL = "<img src=x onerror=\"window.__xss=1\">";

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
/** The service moves page scripts to a deferred file that runs after the shell; so does this. */
const INLINE = /<script>([\s\S]*?)<\/script>/g;
const shippedHtml = (domain) => page(domain).replace(INLINE, "")
  .replace("</body>", `<script defer src="/page/${domain}.js"></script>\n</body>`);
const pageScript = (domain) => [...page(domain).matchAll(INLINE)].map((m) => m[1]).join("\n;\n");
function serve(req, res) {
  const { pathname } = new URL(req.url, "http://harness");
  const domain = pathname.split("/")[1];
  if (["operations", "governance", "settings"].includes(domain)) {
    res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
    return res.end(shippedHtml(domain));
  }
  const script = pathname.match(/^\/page\/(operations|governance|settings)\.js$/);
  if (script) {
    res.writeHead(200, { "content-type": "application/javascript" });
    return res.end(pageScript(script[1]));
  }
  const asset = pathname.match(/^\/assets\/([a-z0-9-]+)\.(css|js)$/);
  const file = asset && path.join(ROOT, "assets", asset[2], `${asset[1]}.${asset[2]}`);
  if (file && fs.existsSync(file)) {
    res.writeHead(200, { "content-type": asset[2] === "css" ? "text/css" : "application/javascript" });
    return res.end(expand(file, path.join(ROOT, "assets")));
  }
  res.writeHead(404);
  return res.end();
}

const controls = CATALOG.map((c, i) => ({
  control_id: c.id, tier: c.tier, evaluation_status: c.id === "fdai.mon.al-24" ? "violated" : "unobserved", advisory_codes: [],
  external_prerequisites_ko: ["진단 설정 필요"], external_prerequisites_en: ["Diagnostic settings"],
  operational_state: i < 20 ? "active" : c.id === "fdai.mon.al-24" ? "needs_policy_configuration" : "degraded_telemetry_silence",
}));
const silent = controls.filter((c) => c.operational_state === "degraded_telemetry_silence").map((c) => c.control_id);
const LIVE = {
  snapshot_kind: "live", live_observer_connected: true, controls,
  console_summary: {
    tiers: [{ tier: "core", registered: 35, working: 20, with_conditions: 3 }, { tier: "extended", registered: 15, working: 0, with_conditions: 0 }],
    causes: [
      { code: "telemetry_silence_auditlogs", severity: "blocker", controls: silent, title_en: "No logs", title_ko: "최근 24시간 동안 로그가 없음: AuditLogs", summary_en: EVIL, summary_ko: EVIL, fix: { kind: "link", href: "/settings/scope", label_en: "Open monitoring scope settings", label_ko: "관제 범위 설정 열기" } },
      { code: "empty_x", severity: "warning", controls: ["fdai.mon.al-24"], policy_key: "cicd_principals", title_en: "List is empty", title_ko: "목록이 비어 있음", summary_en: "s", summary_ko: "요약", remediation_en: "r", remediation_ko: "정책에 등록하세요", fix: { kind: "link", href: "/governance/rules?framework=mandatory-monitoring&control=fdai.mon.al-24", label_en: "Open the rule definition", label_ko: "규칙 정의 열기" } },
      ...[["entra", "https://entra.microsoft.com/"], ["other", "https://example.com/"]].map(([code, href]) => ({ code, severity: "warning", controls: [], title_en: code, title_ko: code, fix: { kind: "instruction", href, label_en: "Open", label_ko: "열기", copy_en: "Do X", copy_ko: "X 하기" } })),
    ],
    notes: [{ code: "quota", controls: ["fdai.mon.al-24"], title_en: "Quota", title_ko: "규칙 한도", summary_en: "Up to `100` rules", summary_ko: "규칙은 `100`개까지", fix: { kind: "none", label_en: "No action needed", label_ko: "조치 필요 없음" } }, { code: "bad", controls: [], title_en: "Bad link", title_ko: "잘못된 링크", fix: { kind: "link", href: "javascript:alert(1)", label_en: "x", label_ko: "x" } }],
  },
};
const OFFLINE = { snapshot_kind: "offline_catalog", unavailable_reason: "core_unreachable", console_summary: null, controls };
const TF = { event_hub: "enable_mandatory_alert_eventhub_intake = true", event_hub_verified: null, webhook: "mandatory_webhook_aad_object_id = \"<id>\"" };
const EH = { mode: "event_hub", local_venue: false, connected: true, topic: "mandatory-alerts", last_alert_ms: null, last_alert_rule: null, alerts_received: 0, alerts_dispatched: 0, last_error: null, webhook_auth_configured: false, activity_log_direct: { subscriptions_total: 2, subscriptions_ok: 2 } };

const failures = [];
let passed = 0;
function check(name, ok, detail) {
  if (ok) passed += 1;
  else failures.push(`${name}${detail === undefined ? "" : ` :: ${JSON.stringify(detail)}`}`);
}

async function open(browser, origin, url, fx, viewport = { width: 1440, height: 900 }) {
  const context = await browser.newContext({ viewport, locale: "ko-KR" });
  if (fx.lang) await context.addInitScript((l) => { window.__testLang = l; }, fx.lang);
  const p = await context.newPage();
  p.errors = [];
  p.on("pageerror", (e) => p.errors.push(String(e.message)));
  await p.route((u) => u.pathname.startsWith("/api/"), (route) => {
    const { pathname } = new URL(route.request().url());
    const send = (body) => route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(body) });
    if (pathname.endsWith("/mandatory-monitoring-readiness")) {
      if (fx.failFirst) { fx.failFirst = false; return send(OFFLINE); }
      return send(fx.readiness || LIVE);
    }
    if (pathname.endsWith("/mandatory-controls")) return send({ total: CATALOG.length, tiers: { core: 35, extended: 15 }, controls: CATALOG });
    if (pathname.endsWith("/mandatory-monitoring-alert-intake")) return send(fx.intake);
    return route.fulfill({ status: 503, contentType: "application/json", body: "{}" });
  });
  await p.goto(origin + url, { waitUntil: "load" });
  if (fx.dark) await p.evaluate(() => document.documentElement.setAttribute("data-theme", "dark"));
  if (fx.lang) await p.evaluate((l) => window.fdaiV1I18n.setLang(l), fx.lang);
  return p;
}
async function shot(p, name, selector) {
  if (!SHOTS) return;
  fs.mkdirSync(SHOTS, { recursive: true });
  await p.waitForTimeout(400);
  await p.locator(selector).screenshot({ path: path.join(SHOTS, `${name}.png`) });
}
const fits = (p, selector) => p.evaluate((s) => {
  const n = document.querySelector(s);
  return n.scrollWidth <= n.clientWidth + 1 && n.getBoundingClientRect().right <= window.innerWidth + 1;
}, selector);
const HANGUL = /[\uAC00-\uD7A3]/;

/** Position after the shell finished its own scrolling, not just the first jump. */
async function staysInView(p, sel) {
  await p.waitForTimeout(2500);
  return p.evaluate((s) => {
    const top = document.querySelector(s).getBoundingClientRect().top;
    return top >= 80 && top < window.innerHeight / 2;
  }, sel);
}

async function readiness(browser, origin) {
  const url = "/operations/detection-readiness";
  const linked = await open(browser, origin, `${url}#mandatoryReadinessCard`, {});
  check("readiness link shows the card", await staysInView(linked, "#mandatoryReadinessCard"));
  await linked.close();
  const starting = await open(browser, origin, url, { failFirst: true });
  check("one missed answer recovers by itself", await starting.waitForSelector("#mandatoryReadinessBody dl", { timeout: 8000 }).then(() => true, () => false));
  await starting.close();
  let p = await open(browser, origin, url, {});
  await p.waitForSelector("#mandatoryReadinessBody dl");
  const text = await p.innerText("#mandatoryReadinessCard");
  check("tiers show working of registered", /20\s*\/ 35개 동작/.test(text) && /0\s*\/ 15개 동작/.test(text), text.slice(0, 200));
  check("largest cause first", (await p.locator("#mandatoryReadinessBody ol > li h4").first().innerText()).includes("AuditLogs"));
  check("values are escaped", !(await p.evaluate(() => window.__xss)) && text.includes("<img src=x"));
  check("a control that needs setup is not called stopped", text.includes("1개 설정 필요") && text.includes(`${silent.length}개 미동작`) && !text.includes("멈춤"), text);
  const external = p.locator('#mandatoryReadinessCard a[href^="https"]');
  check("only the Entra admin center is an external link", (await external.count()) === 1 && (await external.getAttribute("href")) === "https://entra.microsoft.com/" && /noopener/.test(await external.getAttribute("rel")));
  check("unsafe href is never a link", (await p.locator('#mandatoryReadinessCard a[href^="javascript"]').count()) === 0);
  await p.click("#mandatoryReadinessBody summary:has-text('전체 통제')");
  check("all controls listed", (await p.locator("#mandatoryReadinessTable tbody tr").count()) === 50);
  await p.click('[data-mm-filter="setup"]');
  check("needs setup filter", (await p.locator("#mandatoryReadinessTable tbody tr").count()) === 1);
  await p.click('[data-mm-filter="extended"]');
  check("tier filter", (await p.locator("#mandatoryReadinessTable tbody tr").count()) === 15);
  check("filter keeps focus", await p.evaluate(() => document.activeElement?.getAttribute("data-mm-filter") === "extended"));
  await shot(p, "readiness-desktop", "#mandatoryReadinessCard");
  check("readiness has no page error from this feature", !p.errors.some((e) => /mandatory/i.test(e)), p.errors);
  await p.context().close();

  p = await open(browser, origin, url, { lang: "en", dark: true }, { width: 390, height: 844 });
  await p.waitForSelector("#mandatoryReadinessBody dl");
  const en = (await p.innerText("#mandatoryReadinessCard"));
  check("English card has no Korean", !HANGUL.test(en), en.match(/.{0,20}[\uAC00-\uD7A3].{0,20}/)?.[0]);
  check("readiness fits a narrow screen", await fits(p, "#mandatoryReadinessCard"));
  await shot(p, "readiness-narrow-dark-en", "#mandatoryReadinessCard");
  await p.context().close();

  p = await open(browser, origin, url, { readiness: OFFLINE });
  await p.waitForSelector("#mandatoryReadinessBody [role=alert]");
  const off = await p.innerText("#mandatoryReadinessBody");
  check("offline is labelled not live with no number", off.includes("실시간 상태가 아닙니다") && !/\d/.test(off), off);
  check("offline offers retry", (await p.locator("#mandatoryReadinessBody [data-mm-retry]").count()) === 1);
  await shot(p, "readiness-offline", "#mandatoryReadinessCard");
  await p.context().close();
}

async function definitions(browser, origin) {
  const ROWS = "#govMandatoryTbody tr.gov-rule-row";
  const DRAWER = "#govRuleInspector.is-float-open #govMandatoryInspector";
  const rowOf = (id) => `[id="mandatory-row-${id}"]`;
  for (const url of [
    "/governance/rules?framework=mandatory-monitoring&control=fdai.mon.al-24",
    "/governance/rules?view=mandatory&control=fdai.mon.al-24",
  ]) {
    const p = await open(browser, origin, url, {});
    await p.waitForSelector(`${DRAWER} .insp-card`);
    check(`deep link opens the definition: ${url}`, await p.locator("#govMandatoryPane").isVisible() && await p.locator("#govRulesCatalogPane").isHidden());
    check("50 definitions", (await p.locator(ROWS).count()) === 50);
    await p.waitForFunction(() => document.querySelector("#govMandatoryInspector")?.innerText.includes("먼저 조치해 주세요"));
    const body = await p.innerText(DRAWER);
    check("definition shows operations, DET and the setting", /recoveryservices/i.test(body) && body.includes("DET-075") && body.includes("cicd_principals"), body.slice(0, 300));
    check("deep link moves focus to the row", await p.evaluate(() => document.activeElement?.id === "mandatory-row-fdai.mon.al-24"), await p.evaluate(() => document.activeElement?.id));
    check("drawer says what the state means and the last result", body.includes("정책에 필요한 값이 아직 비어 있습니다") && body.includes("위반 탐지") && body.includes("진단 설정 필요"), body.slice(0, 400));
    check("related settings show their titles and open in place", (await p.locator(`${DRAWER} .mm-notes summary`).allInnerTexts()).join() === "규칙 한도");
    await p.click(`${DRAWER} .mm-notes summary`);
    check("names in service text are shown as code", (await p.innerText(`${DRAWER} .mm-notes code`)) === "100");
    const det = p.locator(`${DRAWER} a[href*="item="]`).first();
    check("a detection has a name and opens its rule", /^DET-075 · \S/.test(await det.innerText()) && /item=sub-shield\./.test(await det.getAttribute("href")), await det.innerText());
    check("drawer fits its width", await fits(p, "#govMandatoryInspector"));
    check("chat context names this control", await p.evaluate(async () => {
      document.querySelector('[id="mandatory-row-fdai.mon.al-24"]').click();
      await new Promise((r) => setTimeout(r, 120));
      return window.__FDAI_GOV_ACTIVE_CONTEXT__?.selectedItemId === "fdai.mon.al-24"
        && document.querySelector("#govMandatoryInspector [data-open-chat-context]").getAttribute("data-chat-prompt")?.includes("fdai.mon.al-24");
    }), await p.evaluate(() => window.__FDAI_GOV_ACTIVE_CONTEXT__));
    check("drawer shows only this definition", await p.locator("#govMandatoryDrawerTitle").isVisible() && await p.locator("#inspRuleTitle").isHidden() && await p.locator("#inspActivationBlock").isHidden());
    check("values are escaped in the drawer", !(await p.evaluate(() => window.__xss)));
    await shot(p, "definition-drawer", "body");

    await p.keyboard.press("Escape");
    await p.waitForSelector(DRAWER, { state: "hidden" });
    await shot(p, "definition-desktop", "#govMandatoryPane");
    check("state summary counts the live answer", /동작 20건/.test(await p.innerText("#govMandatoryVisualSummary")), await p.innerText("#govMandatoryVisualSummary"));
    const rail = await p.innerText("#govRulesSideRail");
    check("left menu lists states, areas and tiers", ["운영 상태별", "동작하지 않는 항목", "감시 영역별", "활동 로그", "구분별", "확장 통제"].every((t) => rail.includes(t)), rail);
    await p.click("#govRulesSideRail .cs-subrail-item:has-text('주기 실행·쿼리')");
    check("left menu filters by area", (await p.locator(ROWS).count()) === 3);
    await p.click("#govRulesSideRail .cs-subrail-item:has-text('전체 정의')");
    check("left menu clears the filters", (await p.locator(ROWS).count()) === 50);
    await p.click('[data-mm-bar="state:needs_policy_configuration"]');
    check("summary bar filters the table", (await p.locator(ROWS).count()) === 1 && (await p.inputValue("#govMandatoryStateFilter")) === "needs_policy_configuration");
    check("summary bar keeps focus", await p.evaluate(() => document.activeElement?.dataset.mmBar === "state:needs_policy_configuration"));
    await p.selectOption("#govMandatoryStateFilter", "not_working");
    check("not working filter", (await p.locator(ROWS).count()) === 29);
    await p.click("#govMandatoryActiveFilters .cs-btn");
    check("clear all restores the list", (await p.locator(ROWS).count()) === 50 && await p.locator("#govMandatoryActiveFilters").isHidden());
    await p.selectOption("#govMandatorySectionFilter", "periodic_query");
    check("area filter", (await p.locator(ROWS).count()) === 3);
    await p.selectOption("#govMandatorySectionFilter", "all");
    await p.selectOption("#govMandatoryTierFilter", "extended");
    check("extended filter", (await p.locator(ROWS).count()) === 15);
    await p.fill("#govMandatorySearch", "no such control");
    check("empty result is explained", (await p.innerText("#govMandatoryTbody")).includes("조건에 맞는 항목이 없습니다"));
    await p.fill("#govMandatorySearch", "");

    await p.locator(rowOf("fdai.mon.al-25")).press("Enter");
    await p.waitForSelector(DRAWER);
    check("keyboard opens and URL follows", new URL(p.url()).searchParams.get("control") === "fdai.mon.al-25" && (await p.innerText(DRAWER)).includes("AL-25"), p.url());
    check("keyboard open moves focus into the drawer", await p.evaluate(() => Boolean(document.activeElement?.closest("#govRuleInspector"))));
    await p.keyboard.press("Escape");
    await p.waitForSelector(DRAWER, { state: "hidden" });
    await p.waitForTimeout(150);
    check("closing returns focus to the row", await p.evaluate(() => document.activeElement?.id === "mandatory-row-fdai.mon.al-25"), await p.evaluate(() => document.activeElement?.id));

    await p.click("#govRulesTabRules");
    check("leaving clears the URL and restores the catalog", !new URL(p.url()).searchParams.has("control") && await p.locator("#govMandatoryPane").isHidden() && await p.locator("#govRulesCatalogPane").isVisible(), p.url());
    check("leaving gives the drawer back to the rules", await p.evaluate(() => !document.querySelector("#govRuleInspector").hasAttribute("data-insp-view")));
    await p.click("#govRulesTabMandatory");
    check("coming back starts without filters", (await p.locator(ROWS).count()) === 50 && (await p.inputValue("#govMandatoryTierFilter")) === "all");
    check("rules has no page error from this feature", !p.errors.some((e) => /mandatory/i.test(e)), p.errors);
    await p.context().close();
  }
  for (const [lang, words] of [["ko", ["필수 관제", "설정 필요", "확인된 원인"]], ["en", ["Mandatory monitoring", "Known causes"]]]) {
    const c = await open(browser, origin, "/governance/rules?framework=mandatory-monitoring&control=fdai.mon.al-24", { lang });
    await c.waitForSelector(`${DRAWER} .mm-list li`);
    const sent = [];
    c.on("request", (r) => { if (r.method() === "POST" && /chat/.test(r.url())) sent.push(r.url()); });
    await c.click(`${DRAWER} [data-open-chat-context]`);
    await c.waitForFunction(() => document.querySelector("#chatInput")?.value, null, { timeout: 5000 }).catch(() => {});
    const draft = await c.evaluate(() => document.querySelector("#chatInput")?.value || "");
    check(`chat button opens the chat with a question (${lang})`, await c.locator("#chatInput").isVisible() && ["fdai.mon.al-24", ...words].every((w) => draft.includes(w)), draft);
    check(`the question waits for the operator (${lang})`, sent.length === 0, sent);
    if (lang === "en") check("the English question has no Korean", !HANGUL.test(draft), draft);
    await c.context().close();

    // The rules API is not a fixture here, so the test names the item the drawer would show.
    const r = await open(browser, origin, "/governance/rules?framework=rules-all", { lang });
    await r.evaluate(() => {
      document.querySelector("#inspRuleId").textContent = "sub-shield.test-1";
      document.querySelector("#inspRuleTitle").textContent = "Test rule";
      document.querySelector("#govRuleInspector > .insp-card [data-open-chat-context]").click();
    });
    await r.waitForFunction(() => document.querySelector("#chatInput")?.value, null, { timeout: 5000 }).catch(() => {});
    const ask = await r.evaluate(() => document.querySelector("#chatInput")?.value || "");
    check(`rule chat button drafts a question about the rule (${lang})`, await r.locator("#chatInput").isVisible() && ask.includes("'Test rule'") && ask.includes("(sub-shield.test-1)") && HANGUL.test(ask) === (lang === "ko"), ask);
    await r.context().close();
  }
  const source = fs.readFileSync(path.join(ROOT, "templates/governance/scripts/02b-mandatory-monitoring.js"), "utf8");
  const unnamed = [...new Set(CATALOG.flatMap((c) => c.mitre_techniques))].filter((id) => !source.includes(`"${id}": "`));
  check("every MITRE technique has a name", unnamed.length === 0, unnamed);
  const p = await open(browser, origin, "/governance/rules?framework=mandatory-monitoring&control=fdai.mon.al-22", { lang: "en", readiness: OFFLINE }, { width: 390, height: 844 });
  await p.waitForSelector(`${DRAWER} .insp-card`);
  await p.waitForSelector("#govMandatoryLive [role=alert]", { state: "attached" });
  await shot(p, "definition-drawer-narrow-offline-en", "body");
  const en = `${await p.innerText("#govMandatoryPane")}\n${await p.innerText("#govMandatoryInspector")}\n${await p.innerText("#govMandatoryDrawerTitle")}`;
  check("English definitions have no Korean", !HANGUL.test(en), en.match(/.{0,20}[\uAC00-\uD7A3].{0,20}/)?.[0]);
  check("tab label follows the language", (await p.innerText("#govRulesTabMandatory")).startsWith("Mandatory monitoring"));
  check("offline states are unknown and not counted", en.includes("Live state unknown") && !/\bWorking\b/.test(en) && await p.locator("#govMandatoryStateFilter").isHidden());
  await p.click("#govRuleInspector [data-float-close]");
  check("definitions fit a narrow screen", await fits(p, "#govMandatoryPane"));
  await shot(p, "definition-narrow-offline-en", "#govMandatoryPane");
  await p.context().close();

  const dark = await open(browser, origin, "/governance/rules?framework=mandatory-monitoring", { dark: true });
  await dark.waitForSelector('[data-mm-bar="state:active"]');
  check("no link opens no drawer", await dark.locator(DRAWER).count() === 0);
  await shot(dark, "definition-dark", "#govMandatoryPane");
  await dark.context().close();
}

async function intake(browser, origin) {
  const url = "/settings/integrations#slAzureAlertIntakeCard";
  const card = "#slAzureAlertIntakeCard";
  const live = (status, extra) => ({ availability: "live", status, event_hub_receipt_observed: false, terraform: TF, ...extra });

  let p = await open(browser, origin, url, { intake: live({ ...EH, mode: "none", local_venue: true, connected: false }) });
  await p.waitForFunction(() => document.querySelector("#slAzureAlertIntakeBadge")?.textContent.includes("로컬에서는 해당 없음"));
  check("local is not an error", (await p.locator(`${card} [role=alert]`).count()) === 0 && (await p.locator("#slAzureAlertCheckBtn").count()) === 0);
  check("card has no input", (await p.locator(`${card} input, ${card} textarea`).count()) === 0);
  check("link lands on the card", await p.evaluate(() => document.activeElement?.id === "slAzureAlertIntakeCard"));
  check("the card stays in view after the page settles", await staysInView(p, card));
  await shot(p, "intake-local", card);
  await p.context().close();

  p = await open(browser, origin, url, { intake: { availability: "core_unsupported", status: null, terraform: TF } });
  await p.waitForSelector(`${card} [role=alert]`);
  check("older core is explained", (await p.innerText(card)).includes("이전 버전"));
  await p.context().close();

  const fx = { intake: live(EH) };
  p = await open(browser, origin, url, fx);
  await p.waitForSelector("#slAzureAlertCheckBtn");
  await p.click(`${card} summary`);
  check("step 2 hidden before a receipt", !(await p.innerText(card)).includes("mandatory_alert_eventhub_verified"));
  await p.click("#slAzureAlertCheckBtn");
  await p.waitForFunction(() => document.querySelector("#slAzureAlertCheckLive")?.textContent.includes("기다리는"));
  fx.intake = live({ ...EH, alerts_received: 1, last_alert_ms: 1790000000000, last_alert_rule: "fdai-mon-al-24" }, { event_hub_receipt_observed: true, terraform: { ...TF, event_hub_verified: "mandatory_alert_eventhub_verified = true" } });
  await p.waitForFunction(() => document.querySelector("#slAzureAlertCheckLive")?.textContent.includes("도착했습니다"), null, { timeout: 15000 });
  check("receipt is announced with the rule", (await p.innerText("#slAzureAlertCheckLive")).includes("fdai-mon-al-24"));
  check("step 2 offered after a receipt", (await p.innerText(card)).includes("mandatory_alert_eventhub_verified = true"));
  await p.click('[data-mm-option="webhook"]');
  check("webhook option shows its settings", (await p.innerText(card)).includes("mandatory_webhook_aad_object_id"));
  await shot(p, "intake-webhook", card);
  await p.click('[data-mm-option="event_hub"]');
  await shot(p, "intake-event-hub", card);
  check("settings has no page error from this feature", !p.errors.some((e) => /mandatory|intake/i.test(e)), p.errors);
  await p.context().close();

  p = await open(browser, origin, url, { intake: live({ ...EH, mode: "none", connected: false }), lang: "en" }, { width: 390, height: 844 });
  await p.waitForFunction(() => document.querySelector("#slAzureAlertIntakeBadge")?.textContent.includes("Not set up"));
  const en = await p.innerText(card);
  check("English intake has no Korean", !HANGUL.test(en), en.match(/.{0,20}[\uAC00-\uD7A3].{0,20}/)?.[0]);
  check("intake fits a narrow screen", await fits(p, card));
  await shot(p, "intake-narrow-en", card);
  await p.context().close();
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
  for (const [name, run] of Object.entries({ readiness, definitions, intake })) {
    try {
      await run(browser, origin);
    } catch (e) {
      failures.push(`${name} stopped: ${e.message.split("\n").slice(0, 2).join(" ")}`);
    }
  }
  await browser.close();
  server.close();
  console.log(`${passed} passed, ${failures.length} failed`);
  failures.forEach((f) => console.error(`FAIL ${f}`));
  process.exit(failures.length ? 1 : 0);
})();
