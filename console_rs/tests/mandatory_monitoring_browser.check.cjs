// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
  "rollout_mode", "mitre_techniques", "existing_det_refs",
];
/** Subject, title, criteria and risk come from the words file, as in the handler. */
const WORDS = JSON.parse(fs.readFileSync(path.join(ROOT, "src/domains/governance/mandatory_words.json"), "utf8"));
const DETECTORS = JSON.parse(fs.readFileSync(path.join(ROOT, "../rule-catalog/subscription-security/extended-148-detectors.json"), "utf8")).detectors;
const detections = (c) => c.existing_det_refs.map((id) => DETECTORS.find((d) => d.id === id)).filter(Boolean)
  .map(({ id, rule_id, title_en, title_ko }) => ({ id, rule_id, title_en, title_ko }));
const CATALOG = JSON.parse(fs.readFileSync(path.join(ROOT, "../rule-catalog/subscription-security/mandatory-controls.json"), "utf8")).controls
  .map((c) => ({ ...Object.fromEntries(API_FIELDS.map((k) => [k, c[k]])), ...WORDS[c.id], detections: detections(c) }));
const RULES = DETECTORS.filter((d) => d.rule_id?.startsWith("sub-shield.")).filter((d, i, all) => all.findIndex((x) => x.rule_id === d.rule_id) === i)
  .map((d) => ({ id: d.rule_id, title_ko: d.title_ko, title_en: d.title_en, type: "subscription", source: "subscription-shield", severity: "high", detect_only: true, exemption_allowed: false, on: true, judged: true, violated: 0, checked: 1, at_ms: 1 }));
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
  control_id: c.id, tier: c.tier, evaluation_status: c.id === "fdai.mon.al-24" ? "violated" : i < 20 ? "compliant" : "unobserved", advisory_codes: [],
  external_prerequisites_ko: ["진단 설정 필요"], external_prerequisites_en: ["Diagnostic settings"],
  operational_state: i < 20 ? "active" : c.id === "fdai.mon.al-24" ? "needs_policy_configuration" : "degraded_telemetry_silence",
  watch: i < 20 ? "on" : c.id === "fdai.mon.al-24" ? "tune" : "gap",
}));
const silent = controls.filter((c) => c.operational_state === "degraded_telemetry_silence").map((c) => c.control_id);
const LIVE = {
  snapshot_kind: "live", live_observer_connected: true, controls,
  console_summary: {
    tiers: [{ tier: "core", registered: 35, working: 20, with_conditions: 3 }, { tier: "extended", registered: 15, working: 0, with_conditions: 0 }],
    causes: [
      { code: "telemetry_silence_auditlogs", severity: "blocker", controls: silent, gaps: silent, title_en: "No logs", title_ko: "최근 24시간 동안 로그가 없음: AuditLogs", summary_en: EVIL, summary_ko: EVIL, fix: { kind: "link", href: "/settings/scope", label_en: "Open monitoring scope settings", label_ko: "관제 범위 설정 열기" } },
      { code: "empty_x", severity: "warning", controls: ["fdai.mon.al-24"], gaps: [], policy_key: "cicd_principals", title_en: "List is empty", title_ko: "목록이 비어 있음", summary_en: "s", summary_ko: "요약", remediation_en: "r", remediation_ko: "정책에 등록하세요", fix: { kind: "link", href: "/governance/rules?framework=mandatory-monitoring&control=fdai.mon.al-24", label_en: "Open the rule definition", label_ko: "규칙 정의 열기" } },
      ...[["entra", "https://entra.microsoft.com/"], ["other", "https://example.com/"]].map(([code, href]) => ({ code, severity: "warning", controls: [], gaps: code === "entra" ? ["fdai.mon.ex-06"] : ["fdai.mon.ex-04"], title_en: code, title_ko: code, fix: { kind: "instruction", href, label_en: "Open", label_ko: "열기", copy_en: "Do X", copy_ko: "X 하기" } })),
    ],
    notes: [{ code: "quota", controls: ["fdai.mon.al-24"], title_en: "Quota", title_ko: "규칙 한도", summary_en: "Up to `100` rules", summary_ko: "규칙은 `100`개까지", fix: { kind: "none", label_en: "No action needed", label_ko: "조치 필요 없음" } }, { code: "bad", controls: [], title_en: "Bad link", title_ko: "잘못된 링크", fix: { kind: "link", href: "javascript:alert(1)", label_en: "x", label_ko: "x" } }],
  },
};
/** Right after a start of the service: no check has run yet and the collector has not connected. */
const STARTED = {
  snapshot_kind: "live", live_observer_connected: false, first_check_running: true,
  controls: controls.map((c) => ({ ...c, evaluation_status: "unobserved", operational_state: "first_check", watch: "check" })),
  console_summary: { tiers: LIVE.console_summary.tiers.map((t) => ({ ...t, working: 0, with_conditions: 0 })), causes: [], notes: [] },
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
    if (pathname.endsWith("/rules/index")) return send({ data: { measurement_status: "measured", scope: null, checked_at_ms: 1, named_per_rule: 200, rules: RULES, hits: {}, findings: [] } });
    if (pathname.endsWith("/mandatory-monitoring-alert-intake")) return send(fx.intake);
    if (pathname.endsWith("/settings/logs/flow") && fx.flow) return send(fx.flow);
    if (pathname.endsWith("/settings/defender-plans") && fx.defender) return send(fx.defender);
    if (pathname.endsWith("/settings/logs/defender") && fx.plans) return send(fx.plans);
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
  const url = "/operations/detection-readiness", BODY = "#mandatoryReadinessBody";
  const linked = await open(browser, origin, `${url}#mandatoryReadinessCard`, {});
  check("readiness link shows the card", await staysInView(linked, "#mandatoryReadinessCard"));
  await linked.close();
  const starting = await open(browser, origin, url, { failFirst: true });
  check("one missed answer recovers by itself", await starting.waitForSelector(`${BODY} .dw-item`, { timeout: 8000 }).then(() => true, () => false));
  await starting.close();
  const plan = (item, more) => ({ item, workspace_configured: true, workspaces: [{ id: "/w", name: "log" }], targets: [], target_total: 4, may_change: true, last: null, ...more });
  const flowCause = { code: "egress_paths_unwatched", severity: "warning", setup: "flow", controls: ["fdai.mon.ex-04"], gaps: ["fdai.mon.ex-04"], title_en: "t", title_ko: "t", summary_en: "s", summary_ko: "s" };
  const withFlow = { ...LIVE, console_summary: { ...LIVE.console_summary, causes: [...LIVE.console_summary.causes, flowCause] } };
  let p = await open(browser, origin, url, { readiness: withFlow, flow: plan("flow") });
  await p.waitForSelector(`${BODY} .dw-item`);
  await p.waitForFunction(() => !document.querySelector("#mandatoryReadinessCard").hasAttribute("aria-busy"));
  const figures = await p.innerText("#detCoverageSummaryItems"), text = await p.innerText("#mandatoryReadinessCard");
  check("the figures say how many detect and how many do not", /탐지 중인 관제\s*21\s*전체 50개/.test(figures) && figures.includes(String(silent.length)), figures);
  check("the setting that blinds the most comes first", (await p.locator(`${BODY} h4`).first().innerText()).includes("로그인"), text);
  check("what is missed is said with names, not with codes", text.includes("허용하지 않은 인터넷 통신") && !/fdai\.mon|telemetry_silence/.test(text), text);
  check("values are escaped", !(await p.evaluate(() => window.__xss)));
  check("only the Entra admin center is an external link", (await p.locator('#mandatoryReadinessCard a[href^="https"]').count()) === 1);
  check("unsafe href is never a link", (await p.locator('.panel-view:not([hidden]) a[href^="javascript"]').count()) === 0);
  const [popup] = await Promise.all([p.waitForEvent("popup"), p.locator(`${BODY} .dw-item`, { hasText: "네트워크 흐름 기록" }).getByRole("button", { name: "켜기" }).click()]);
  check("one click opens the setup window", /\/setup\/logs\?item=flow&lang=ko$/.test(popup.url()), popup.url());
  await popup.close();
  const rows = p.locator("#detControlsBody .fp-list > li"), chip = (name) => p.locator("#detControlsTools .fp-chip", { hasText: name });
  while (await p.locator("#detControlsBody .fp-more").count()) await p.click("#detControlsBody .fp-more");
  check("all controls listed", (await rows.count()) === 50, await rows.count());
  await chip("더 정확하게").click();
  check("filter for what can be more exact", (await rows.count()) === 1);
  check("filter keeps focus", await p.evaluate(() => document.activeElement?.getAttribute("aria-pressed") === "true"));
  check("a control leads to its alerts", (await rows.first().locator("a").getAttribute("href")) === "/governance/rules?tab=watch&item=fdai.mon.al-24");
  await chip("전체").click();
  await p.selectOption("#detControlsTier", "extended");
  check("tier filter", (await chip("전체").innerText()).includes("15"));
  await shot(p, "readiness-desktop", ".panel-view:not([hidden])");
  check("readiness has no page error", !p.errors.length, p.errors);
  await p.context().close();

  p = await open(browser, origin, url, { readiness: withFlow, flow: plan("flow", { last: { phase: "applied", at_ms: 1 } }) });
  const on = p.locator(`${BODY} .dw-item`, { hasText: "네트워크 흐름 기록" });
  await on.getByRole("button", { name: "상태 확인" }).waitFor();
  check("logs that were just turned on wait for their first records", (await on.innerText()).includes("첫 기록 대기"));
  await p.context().close();
  p = await open(browser, origin, url, { readiness: withFlow, flow: plan("flow", { may_change: false }) });
  const how = p.locator(`${BODY} .dw-item`, { hasText: "네트워크 흐름 기록" }).getByRole("link", { name: "켜는 방법" });
  await how.waitFor();
  check("who may not change it is led to the instructions", (await how.getAttribute("href")) === "/governance/rules?tab=watch&item=setup%3Aflow", await how.getAttribute("href"));
  await p.context().close();

  p = await open(browser, origin, url, { lang: "en", dark: true, readiness: withFlow, flow: plan("flow") }, { width: 390, height: 844 });
  await p.waitForSelector(`${BODY} .dw-item`);
  for (const id of ["#mandatoryReadinessCard", "#detExactCard", "#detChoiceCard", "#detControlsCard"]) {
    if (await p.locator(id).isHidden()) continue;
    const en = await p.innerText(id);
    check(`English card has no Korean: ${id}`, !HANGUL.test(en), en.match(/.{0,20}[\uAC00-\uD7A3].{0,20}/)?.[0]);
    check(`fits a narrow screen: ${id}`, await fits(p, id));
  }
  await shot(p, "readiness-narrow-dark-en", "#mandatoryReadinessCard");
  await p.context().close();

  for (const [lang, words, wrong] of [["ko", "50개를 아직 확인하고 있습니다", /탐지 못 함|연결되지 않았습니다|켤 것이 없습니다/], ["en", "still checking 50 controls", /Detects nothing|not connected|Nothing to turn on/]]) {
    p = await open(browser, origin, url, { readiness: STARTED, lang });
    await p.waitForSelector(`${BODY} [role=status]:not(.fp-loading)`);
    const said = await p.innerText(BODY);
    check(`a service that just started is checking, not blind (${lang})`, said.includes(words) && !wrong.test(said), said);
    await p.context().close();
  }

  p = await open(browser, origin, url, { readiness: OFFLINE });
  await p.waitForSelector(`${BODY} [role=alert]`);
  const off = await p.innerText(BODY);
  check("offline is unknown with no number", off.includes("지금 상태를 알 수 없습니다") && !/\d/.test(off), off);
  check("offline offers retry and shows no list", (await p.locator(`${BODY} [data-mm-retry]`).count()) === 1 && await p.locator("#detControlsCard").isHidden());
  check("offline figures are not zero", (await p.innerText("#detCoverageSummaryItems")).includes("미측정"));
  await p.context().close();
}

async function definitions(browser, origin) {
  const PANEL = "#rx .rx-panel";
  const ROWS = "#rx .sh-cell[data-open^='fdai.mon.']";
  const URL_24 = "/governance/rules?framework=mandatory-monitoring&control=fdai.mon.al-24";
  const loaded = (p, words) => p.waitForFunction((w) => document.querySelector("#rx")?.innerText.includes(w), words);
  const press = (p, value) => p.click(`#rx [data-fset="${value}"]`);
  for (const url of [URL_24, "/governance/rules?view=mandatory&control=fdai.mon.al-24"]) {
    const p = await open(browser, origin, url, {});
    await p.waitForSelector(`${PANEL} h3`);
    await loaded(p, "관제 50개 중");
    check(`deep link opens the definition: ${url}`, await p.locator('#rx [role=tab][data-tab="watch"][aria-selected=true]').count() === 1);
    check("50 definitions", (await p.locator(ROWS).count()) === 50, await p.locator(ROWS).count());
    await p.evaluate(() => document.querySelectorAll("#rx .rx-panel details").forEach((d) => { d.open = true; }));
    const body = await p.innerText(PANEL);
    check("definition shows operations, DET and the setting", /recoveryservices/i.test(body) && body.includes("DET-075") && body.includes("정책에 등록하세요"), body.slice(0, 400));
    check("panel says what the state means and what must be in place", body.includes("마지막 점검에서 기준과 다른 상태가 발견됐습니다.") && body.includes("진단 설정 필요"), body.slice(0, 400));
    check("related settings show their titles", body.includes("규칙 한도"));
    check("names in service text are shown as code", (await p.locator(`${PANEL} details code`).allInnerTexts()).includes("100"));
    check("a linked detection opens its rule", await p.waitForSelector(`${PANEL} [data-rule^="sub-shield."]`, { state: "attached", timeout: 5000 }).then(() => true, () => false));
    check("an attack technique has its name", /T1\d{3}(\.\d{3})? [A-Z]/.test(body), body);
    check("panel fits its width", await fits(p, PANEL));
    check("values are escaped in the panel", !(await p.evaluate(() => window.__xss)));
    await shot(p, "definition-panel", "body");

    await p.keyboard.press("Escape");
    await p.waitForSelector(PANEL, { state: "detached" });
    check("closing returns focus to the row", await p.evaluate(() => document.activeElement?.dataset.open === "fdai.mon.al-24"), await p.evaluate(() => document.activeElement?.outerHTML.slice(0, 80)));
    await shot(p, "definition-desktop", "#rx");
    check("the headline counts what runs", (await p.innerText("#rx .rx-hero")).includes("관제 50개 중 21개 탐지 중"), await p.innerText("#rx .rx-hero"));
    check("the six subjects hold every control", (await p.locator("#rx .sh-sheet:not(.is-set) h3").count()) === 6);
    await press(p, "s=blind");
    check("what cannot be checked stands out and the rest stays in place", (await p.locator(`${ROWS}:not(.is-dim)`).count()) === 29 && (await p.locator(ROWS).count()) === 50, await p.locator(`${ROWS}:not(.is-dim)`).count());
    await press(p, "s=blind");
    check("a second click shows all again", (await p.locator(`${ROWS}.is-dim`).count()) === 0);
    await p.click("#rx .rx-filter > summary");
    await p.selectOption('#rx [data-fpick="tier"]', "extended");
    check("extended filter", (await p.locator(ROWS).count()) === 15);
    check("the filter menu stays open and says that a filter is set", await p.locator("#rx .rx-filter[open]").count() === 1 && (await p.innerText("#rx .rx-filter > summary")).includes("1"), await p.innerText("#rx .sh-bar"));
    await p.fill("#rx .rx-search", "no such control");
    await loaded(p, "조건에 맞는 항목이 없습니다");
    await p.fill("#rx .rx-search", "");
    await p.waitForFunction((r) => document.querySelectorAll(r).length === 15, ROWS);

    await p.locator('#rx [data-open="fdai.mon.al-25"]').press("Enter");
    await p.waitForSelector(PANEL);
    check("keyboard opens and URL follows", new URL(p.url()).searchParams.get("item") === "fdai.mon.al-25" && new URL(p.url()).searchParams.get("tab") === "watch", p.url());
    await p.click('#rx [role=tab][data-tab="rules"]');
    check("leaving clears the item in the URL", !new URL(p.url()).searchParams.has("item") && new URL(p.url()).searchParams.get("tab") === "rules", p.url());
    await p.click('#rx [role=tab][data-tab="watch"]');
    check("coming back starts without filters", (await p.locator(ROWS).count()) === 50 && (await p.inputValue('#rx [data-fpick="tier"]')) === "");
    check("rules has no page error", p.errors.length === 0, p.errors);
    await p.context().close();
  }
  for (const [lang, words] of [["ko", "현재 상태와 조치 방법"], ["en", "Tell me the current state of"]]) {
    const c = await open(browser, origin, URL_24, { lang });
    await c.waitForSelector(`${PANEL} [data-job="chat"]`);
    const sent = [];
    c.on("request", (r) => { if (r.method() === "POST" && /chat/.test(r.url())) sent.push(r.url()); });
    await c.click(`${PANEL} [data-job="chat"]`);
    await c.waitForFunction(() => document.querySelector("#chatInput")?.value, null, { timeout: 5000 }).catch(() => {});
    const draft = await c.evaluate(() => document.querySelector("#chatInput")?.value || "");
    check(`chat button opens the chat with a question (${lang})`, await c.locator("#chatInput").isVisible() && draft.includes("fdai.mon.al-24") && draft.includes(words), draft);
    check(`the question waits for the operator (${lang})`, sent.length === 0, sent);
    if (lang === "en") check("the English question has no Korean", !HANGUL.test(draft), draft);
    await c.context().close();
  }
  const p = await open(browser, origin, "/governance/rules?framework=mandatory-monitoring&control=fdai.mon.al-22", { lang: "en", readiness: OFFLINE }, { width: 390, height: 844 });
  await loaded(p, "Unknown whether the checks run");
  await shot(p, "definition-panel-narrow-offline-en", "body");
  const en = await p.evaluate(() => document.querySelector("#rx").textContent);
  check("English definitions have no Korean", !HANGUL.test(en), en.match(/.{0,20}[\uAC00-\uD7A3].{0,20}/)?.[0]);
  check("offline states are unknown and not counted", en.includes("The state is unknown, because the monitoring service did not answer.") && !en.includes("checks are detecting") && (await p.locator('#rx [data-fset^="s="]').evaluateAll((l) => l.map((x) => x.dataset.fset))).join() === "s=blind");
  await p.click("#rx [data-close]");
  check("definitions fit a narrow screen", await fits(p, "#rx"));
  await shot(p, "definition-narrow-offline-en", "#rx");
  await p.context().close();

  for (const [lang, words] of [["ko", "50개 확인 중"], ["en", "50 still being checked"]]) {
    const c = await open(browser, origin, "/governance/rules?framework=mandatory-monitoring&control=fdai.mon.al-22", { lang, readiness: STARTED });
    await loaded(c, words);
    const text = await c.innerText(PANEL);
    check(`a check that has not run since the start says so (${lang})`, text.includes(lang === "ko" ? "아직 확인하고 있습니다" : "still checking"), text.slice(0, 300));
    await shot(c, `definition-started-${lang}`, "body");
    await c.context().close();
  }

  const dark = await open(browser, origin, "/governance/rules?framework=mandatory-monitoring", { dark: true });
  await loaded(dark, "관제 50개 중");
  check("no link opens no panel", await dark.locator(PANEL).count() === 0);
  await shot(dark, "definition-dark", "#rx");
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

/** Networks that leave over a firewall of another vendor, over none, and one that hosts apps. */
async function waysOut(browser, origin) {
  const PANEL = "#rx .rx-panel";
  const way = (name, way_out, watch, more = {}) => ({ network_id: `/subscriptions/s/resourcegroups/rg/providers/microsoft.network/virtualnetworks/${name}`, subscription_id: "s", subnets: ["one", "two"], way_out, guard_id: "", hop: "", apps: false, flow_log: false, watch, watched_by: [], ...more });
  const egress_paths = [
    way("vnet-app", "appliance", "watched", { guard_id: "/subscriptions/s/virtualmachines/vm-firewall", hop: "10.0.0.4" }),
    way("vnet-web", "appliance", "blocked_only", { guard_id: "/subscriptions/s/virtualmachines/vm-firewall", hop: "10.0.0.4", apps: true }),
    way("vnet-test", "direct", "unwatched"), way(EVIL, "unknown_hop", "waiting", { hop: "10.0.9.9", subnets: [EVIL] }),
    way("vnet-hub", "learned", "unreadable"),
  ];
  const egress_unread_logs = [{ source: "Cisco", reason: "syslog", sample: "" }, { source: EVIL, reason: "unknown_action", sample: EVIL }, { source: "Fortinet Fortigate", reason: "no_traffic", sample: "" }];
  const cause = { code: "egress_paths_unwatched", severity: "warning", controls: ["fdai.mon.ex-04"], policy_key: "egress_paths", title_en: "t", title_ko: "t", summary_en: "s", summary_ko: "s" };
  const readiness = { ...LIVE, egress_paths, egress_unread_logs, console_summary: { ...LIVE.console_summary, causes: [...LIVE.console_summary.causes, cause] } };
  const flow = { item: "flow", workspace_configured: true, workspaces: [{ id: "/w", name: "log" }], targets: [], target_total: 4, may_change: true, last: null };
  for (const lang of ["ko", "en"]) {
    const p = await open(browser, origin, "/governance/rules?tab=watch&item=setup:flow", { readiness, flow, lang }, lang === "en" ? { width: 390, height: 844 } : undefined);
    await p.waitForSelector(`${PANEL} .rx-ways`);
    const body = await p.innerText(PANEL);
    const words = lang === "ko" ? ["5개 중 1개 감시 중", "읽지 못하는 방화벽 로그 3개", "CEF 형식이 아닌", "받은 경로를 따라", "vm-firewall", "막은 통신만 보임", "CommonSecurityLog"] : ["1 of 5 ways", "3 firewall logs", "plain syslog", "learned from VPN", "vm-firewall", "Only blocked traffic seen", "CommonSecurityLog"];
    check(`ways out are listed (${lang})`, words.every((w) => body.includes(w)), body);
    check(`unwatched ways come first (${lang})`, (await p.innerText(`${PANEL} .rx-ways >> nth=1 >> li:last-child`)).includes("vnet-app"));
    check(`no error, no foreign markup, fits (${lang})`, !p.errors.length && !(await p.evaluate(() => window.__xss)) && await fits(p, PANEL), p.errors);
    if (lang === "en") check("no Korean in English", !HANGUL.test((await p.locator(`${PANEL} .rx-ways`).allInnerTexts()).join(" ")));
    await p.locator(`${PANEL} .rx-ways`).first().scrollIntoViewIfNeeded();
    await shot(p, `ways-out-${lang}`, PANEL);
    await p.context().close();
  }
}

/** Defender plans of three subscriptions. Only an Owner gets buttons, and they open the setup window. */
async function defenderPlans(browser, origin) {
  const PANEL = "#rx .rx-panel", none = { unit_usd: null };
  const plan = (name, needed, unit, unit_usd, subscriptions) => ({ name, needed, unit, unit_usd, subscriptions });
  const plans = [
    plan("StorageAccounts", true, "resource", 9.78, [{ id: "a", on: true, units: 2, usd: 19.56, scans_uploads: true }, { id: "b", on: false, units: 3, usd: 29.35, trial_days: 30 }, { id: "c", on: true, sub_plan: "PerTransaction", by_use: true }]),
    plan("KeyVaults", true, "resource", 0.25, [{ id: "a", on: true, units: 1, usd: 0.25, trial_days: 12 }, { id: "b", on: true, units: 0, usd: 0 }]),
    plan("AI", true, "million_tokens", 0.8, [{ id: "a", on: false, trial_days: 30 }]),
    plan("VirtualMachines", false, "resource", 14.6, [{ id: "a", on: false, units: 5, usd: 73 }]),
  ];
  const report = { read_at_ms: Date.now(), prices_at_ms: Date.now(), unread: ["d"], plans };
  const names = { a: "Production", b: EVIL, c: "Test", d: "Archive" };
  for (const lang of ["ko", "en"]) {
    const ko = lang === "ko";
    const p = await open(browser, origin, "/governance/rules?tab=watch&item=defender:plans", { defender: { report, names }, lang }, ko ? undefined : { width: 390, height: 844 });
    await p.waitForSelector(`${PANEL} .rx-plans`);
    const totals = await p.innerText(`${PANEL} .rx-cost`);
    // On: 19.56 + 0.25. Missing and needed: 29.35, without the 73 of a plan that monitoring does not need.
    check(`totals hold only what is on or needed (${lang})`, totals.includes("$19.81") && totals.includes("$29.35") && !totals.includes("73"), totals);
    await shot(p, `defender-${lang}`, PANEL);
    for (const s of await p.locator(`${PANEL} .rx-plans summary`).all()) await s.click();
    const body = await p.innerText(PANEL);
    const words = ko ? ["3개 구독 중 1개 꺼짐", "모두 켜면 월 +$29.35", "처음 30일 무료", "무료 기간 12일 남음", "토큰 100만 개에 $0.80", "쓰는 만큼", "올린 파일 검사", "확인하지 못한 구독 1개", "Archive"]
      : ["off in 1 of 3 subscriptions", "+$29.35 a month for all", "first 30 days free", "12 free days left", "$0.80 per million tokens", "by use", "scans of uploaded files", "1 subscription not read", "Archive"];
    check(`plans tell their state and cost (${lang})`, words.every((w) => body.includes(w)), words.filter((w) => !body.includes(w)));
    check(`nothing here changes a plan (${lang})`, !(await p.locator(`${PANEL} :is(form, input, .rx-act, .rx-btn)`).count()));
    check(`no error, no foreign markup, fits (${lang})`, !p.errors.length && !(await p.evaluate(() => window.__xss)) && await fits(p, PANEL), p.errors);
    if (!ko) check("no Korean in the English plans", !HANGUL.test(body), body.match(/.{0,20}[\uAC00-\uD7A3].{0,20}/)?.[0]);
    await shot(p, `defender-open-${lang}`, PANEL);
    await p.context().close();
  }
  // Without a price list there is a count and no cost, and above all no zero.
  const blind = plans.map((x) => ({ ...x, ...none, subscriptions: x.subscriptions.map(({ usd, ...s }) => s) }));
  const p = await open(browser, origin, "/governance/rules?tab=watch&item=defender:plans", { defender: { report: { ...report, prices_at_ms: null, plans: blind }, names }, lang: "ko" });
  await p.waitForSelector(`${PANEL} .rx-plans`);
  const body = await p.innerText(PANEL);
  check("an unknown cost is not a zero", body.includes("계산 못함") && body.includes("가격표를 읽지 못함") && !body.includes("$"), body);
  await p.context().close();
  // An Owner: a button where a plan is off, an undo only where FDAI turned the plan on.
  const step = (scope, name, phase, made) => ({ scope, records: [{ plan: name, phase, made, at_ms: report.read_at_ms + 1000 }] });
  const setup = { may_change: true, bodies: { on: { StorageAccounts: {}, KeyVaults: {}, VirtualMachines: {} } }, workspaces: [], targets: [{ scope: "a", records: [] }, step("b", "KeyVaults", "applied", true)] };
  setup.targets[0] = step("a", "VirtualMachines", "applied", true);
  const o = await open(browser, origin, "/governance/rules?tab=watch&item=defender:plans", { defender: { report, names }, plans: setup, lang: "en" }, { width: 390, height: 844 });
  await o.waitForSelector(`${PANEL} .rx-plans`);
  for (const s of await o.locator(`${PANEL} .rx-plans summary`).all()) await s.click();
  const links = await o.locator(`${PANEL} [data-job="setup-open"]`).evaluateAll((all) => all.map((b) => `${b.textContent} ${b.dataset.more}`));
  check("an Owner gets a button only where it can do something", JSON.stringify(links) === JSON.stringify(["See the cost and turn on &scope=b&plan=StorageAccounts", "Undo &scope=b&plan=KeyVaults&do=undo", "Undo &scope=a&plan=VirtualMachines&do=undo"]), links);
  const [popup] = await Promise.all([o.waitForEvent("popup"), o.locator(`${PANEL} [data-job="setup-open"]`).first().click()]);
  check("the button opens the setup window for that plan", /\/setup\/logs\?item=defender&scope=b&plan=StorageAccounts&lang=en$/.test(popup.url()), popup.url());
  check("the buttons fit on a phone", !o.errors.length && await fits(o, PANEL), o.errors);
  await shot(o, "defender-owner", PANEL);
  await o.context().close();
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
  for (const [name, run] of Object.entries({ readiness, definitions, intake, waysOut, defenderPlans })) {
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
