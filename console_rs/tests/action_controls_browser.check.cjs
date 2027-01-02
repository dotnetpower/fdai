// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check for the emergency stop, the mode of an action, failed events, drafted rules and
// scheduled Python tasks on /governance/promotion-gates. It assembles the shipped templates and drives headless Chromium
// through Playwright. The API is a fixture; tests/agent_controls_roles.rs covers the Rust routes.
//
// Run: node console_rs/tests/action_controls_browser.check.cjs
// Exit codes: 0 = every assertion passed, 1 = an assertion failed, 2 = needs-infrastructure.
const http = require("node:http");
const fs = require("node:fs");
const path = require("node:path");

const ROOT = path.join(__dirname, "..");
const PAGE = "/governance/promotion-gates";
const HANGUL = /[\uAC00-\uD7A3]/;
const INLINE = /<script>([\s\S]*?)<\/script>/g;
const TLS = "remediate.set-tls-policy";
const FORM = "[data-act-form]";

const action = (action_type, extra) => ({
  action_type, description: "What it does", mode: "shadow", executable: true, ready: false, decided: 0, agreed: 0, accuracy: 0,
  min_shadow_samples: 50, min_accuracy: 0.95, shadow_days: 20, min_shadow_days: 14, changed_by: "", changed_at: null, reason: "", ...extra,
});
const controls = (extra) => ({
  kill_switch: { stopped: false, actor: "", reason: "", changed_at: null },
  executor_connected: true,
  failed_events: 3,
  actions: [
    action("ops.start-vm", { mode: "enforce", ready: true, decided: 64, agreed: 63, accuracy: 0.984, changed_by: "Kim", changed_at: "2026-01-01T00:00:00Z", reason: "ok" }),
    action(TLS, { ready: true, decided: 52, agreed: 51, accuracy: 0.98 }),
    action("ops.scale-in", { decided: 12, agreed: 9, accuracy: 0.75, shadow_days: 3 }),
    action("remediate.enable-rbac", { executable: false, decided: 80, agreed: 80, accuracy: 1 }),
  ],
  drafts: [{ candidate_id: "c1", rule_id: "draft.<img src=x onerror=window.injected=1>", resource_type: "vm", severity: "high", evidence: 7, created_at: "2026-01-01T00:00:00Z" }],
  budgets: [
    { scope: "scope-a", currency: "USD", month: "2026-12", spent: 40, expected: 62, monthly: null, actor: "", changed_at: "" },
    { scope: "scope-b", currency: "KRW", month: "2026-12", spent: 90000, expected: 140000, monthly: 100000, actor: "Kim", changed_at: "2026-01-01T00:00:00Z" },
  ],
  objectives: [
    { resource_ref: "/s/web-a", resource_type: "compute.web-app", good_percent: 99.95, measured_hours: 24, state: "not_measured", target: null, actor: "", changed_at: "" },
    { resource_ref: "/s/web-b", resource_type: "compute.web-app", good_percent: 99.8, measured_hours: 600, state: "used_up", target: 99.9, left_percent: -100, actor: "Kim", changed_at: "2026-01-01T00:00:00Z" },
    { resource_ref: "/s/web-c", resource_type: "", good_percent: null, measured_hours: 0, state: "not_measured", target: 99.9, actor: "Kim", changed_at: "2026-01-01T00:00:00Z" },
    { measure: "recovery_point", resource_ref: "/s/vm-old", age_hours: 30.4, no_point: false, state: "too_old", target: 24, actor: "Kim", changed_at: "2026-01-01T00:00:00Z" },
    { measure: "recovery_point", resource_ref: "/s/vm-none", age_hours: null, no_point: true, state: "not_measured", target: null, actor: "", changed_at: "" },
    { measure: "response_time", resource_ref: "/s/web-slow", metric: "averageresponsetime", average_ms: 2345, good_percent: 41.5, measured_hours: 30, state: "burns_fast", target: 1000, actor: "Kim", changed_at: "2026-01-01T00:00:00Z" },
    { measure: "response_time", resource_ref: "/s/web-new", metric: "averageresponsetime", average_ms: 180, good_percent: null, measured_hours: 3, state: "not_measured", target: null, actor: "", changed_at: "" },
    { measure: "recovery_time", resource_ref: "/s/db-late", open_hours: 5.24, longest_hours: null, recovered: 0, state: "too_long", target: 4, actor: "Kim", changed_at: "2026-01-01T00:00:00Z" },
    { measure: "recovery_time", resource_ref: "/s/db-calm", open_hours: null, longest_hours: 0.5, recovered: 2, state: "not_measured", target: null, actor: "", changed_at: "" },
  ],
  learned_rules: [{ id: "active:tls.old|x", rule_id: "tls.old", action_type: TLS, effect: "stop_proposing", reason: "", active_since: "2026-01-01T00:00:00Z" }],
  ...extra,
});

const VM = "scope-1/resource-group/rg-a/providers/microsoft.compute/virtualmachines/vm-a";
const REF = `python-task:disk-check@1.0.0#${"a".repeat(64)}`;
const python = () => ({
  tasks: [{ artifact_ref: REF, task_id: "disk-check", version: "1.0.0", entrypoint: "main.py", timeout_seconds: 60, created_by: "Kim", created_at: "2026-01-01T00:00:00+00:00" }],
  schedules: [
    { schedule_id: "nightly", name: "nightly", cron: "30 2 * * *", artifact_ref: REF, reason: "<img src=x onerror=window.injected=1>", resource_ref: VM, enabled: true, last_run: "2026-01-02T02:30:00+00:00", created_by: "Kim" },
    { schedule_id: "weekly", name: "weekly", cron: "0 9 * * 1", artifact_ref: REF, reason: "check the disk", resource_ref: VM, enabled: false, last_run: "2026-01-02T02:31:12.5+00:00", created_by: "Kim" },
  ],
  time_zone: "UTC",
});
const COMPARED = {
  now: { verdicts: 7, without_a_person: 0, with_a_person: 0, not_proposed: 7 },
  then: { verdicts: 7, without_a_person: 2, with_a_person: 5, not_proposed: 0 },
};

function expand(file, base) {
  return fs.readFileSync(file, "utf8").split("\n").map((line) => {
    const m = line.trim().match(/^(?:<!-- @include:\s*(\S+)\s*-->|\/\* @include:\s*(\S+)\s*\*\/)$/);
    return m ? expand(path.join(base, m[1] || m[2]), base) : line;
  }).join("\n");
}
function page() {
  const shell = '<script defer src="/assets/fdai-console-shell.js"></script>';
  return expand(path.join(ROOT, "templates/governance.html"), path.join(ROOT, "templates"))
    .replace(shell, `${shell}\n${["i18n", "live"].map((name) => `<script defer src="/assets/fdai-console-${name}.js"></script>`).join("\n")}`);
}
function serve(req, res) {
  const { pathname } = new URL(req.url, "http://harness");
  const send = (type, body) => { res.writeHead(200, { "content-type": type }); res.end(body); };
  if (pathname === "/page/governance.js") return send("application/javascript", [...page().matchAll(INLINE)].map((m) => m[1]).join("\n;\n"));
  if (pathname.startsWith("/governance")) return send("text/html; charset=utf-8", page().replace(INLINE, "").replace("</body>", '<script defer src="/page/governance.js"></script>\n</body>'));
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

/** `fx.state` and `fx.python` are what Core reports; a POST without an answer in `fx` changes it through `fx.apply`. */
async function open(browser, origin, fx, { width = 1440, query = "" } = {}) {
  const context = await browser.newContext({ viewport: { width, height: 900 }, locale: "ko-KR" });
  const p = await context.newPage();
  p.sent = [];
  p.errors = [];
  p.on("pageerror", (e) => p.errors.push(String(e.message)));
  await p.route((u) => u.pathname.startsWith("/api/"), (route) => {
    const req = route.request();
    const { pathname } = new URL(req.url());
    const send = (status, body) => route.fulfill({ status, contentType: "application/json", body: JSON.stringify(body) });
    const control = pathname.match(/\/agents\/controls(\/[a-z-]+)?$/);
    if (pathname.endsWith("/ontology/instances") && fx.machines) return send(200, { data: { items: fx.machines, total: fx.machines.length } });
    if (!control) return pathname.endsWith(PAGE) && fx.stored ? send(200, fx.stored) : send(503, {});
    if (req.method() === "GET" && control[1]) return fx.python ? send(200, fx.python) : send(503, { error: fx.down || "core_unsupported" });
    if (req.method() === "GET") return fx.state ? send(200, fx.state) : send(503, { error: fx.down });
    p.sent.push([control[1], req.postDataJSON()]);
    if (fx.refuse) return send(...fx.refuse);
    fx.apply?.(req.postDataJSON());
    return send(200, control[1] === "/redrive" ? { redriven: 3 } : control[1] === "/what-if" ? fx.compared : {});
  });
  await p.goto(origin + PAGE + query, { waitUntil: "load" });
  if (fx.english) await p.evaluate(() => window.fdaiV1I18n.setLang("en"));
  await p.waitForFunction(() => !/확인 중|Checking/.test(document.querySelector("#actStopBadge").textContent), null, { timeout: 8000 });
  return p;
}
const says = (p, selector, text) => p.waitForFunction(([s, t]) => document.querySelector(s)?.textContent.includes(t), [selector, text], { timeout: 8000 });
const focus = (p) => p.evaluate(() => document.activeElement.id);
async function answer(p, reason) {
  await p.fill(`${FORM} textarea[id$=Reason]`, reason);
  await p.click(`${FORM} button[type=submit]`);
}
async function close(p, name) {
  check(`${name}: no script error`, p.errors.length === 0, p.errors.join(" | "));
  await p.context().close();
}

async function stopAndAllow(browser, origin) {
  const state = controls();
  const p = await open(browser, origin, { state, apply: (b) => { state.kill_switch = { stopped: b.stopped, actor: "Kim", reason: b.reason, changed_at: "2026-01-02T00:00:00Z" }; } });
  await p.click("#actStopBtn");
  check("the form says what it does not do", (await p.innerText(FORM)).includes("이미 끝난 변경은 되돌리지 않습니다"));
  check("a reason is optional", (await p.innerText(FORM)).includes("이유 (선택") && p.sent.length === 0);
  await p.keyboard.press("Escape");
  check("Escape closes the form and returns the focus", (await p.locator(FORM).count()) === 0 && (await focus(p)) === "actStopBtn");
  await p.click("#actStopBtn");
  await answer(p, " 장애 ");
  await says(p, "#actStopMessage", "모든 변경을 중지했습니다");
  check("the stop is sent once with its reason", JSON.stringify(p.sent) === JSON.stringify([["/kill-switch", { stopped: true, reason: "장애" }]]), JSON.stringify(p.sent));
  check("the card shows who and why", /중지됨[\s\S]*Kim[\s\S]*장애/.test(await p.innerText("#actStopCard")), await p.innerText("#actStopCard"));
  await p.click(`[data-promo-id="${TLS}"]`);
  check("an action says that all changes are stopped", (await p.innerText("#promoModeNote")).includes("모든 변경이 중지되어"));
  await close(p, "stop");
}

async function refresh(browser, origin) {
  const state = controls();
  const p = await open(browser, origin, { state });
  await p.selectOption("#actDraftList select", TLS);
  await p.focus("#actStopBtn");
  state.kill_switch = { stopped: true, actor: "Lee", reason: "elsewhere", changed_at: "2026-01-02T00:00:00Z" };
  await p.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
  await says(p, "#actStopCard", "Lee");
  check("a refresh keeps the focus and the chosen action", (await focus(p)) === "actStopBtn" && (await p.inputValue("#actDraftList select")) === TLS);
  await close(p, "refresh");
}

async function modes(browser, origin) {
  const state = controls();
  const p = await open(browser, origin, { state, apply: (b) => { state.actions.find((a) => a.action_type === b.action_type).mode = b.mode; } }, { query: "?item=ops.scale-in" });
  await says(p, "#fdaiDrawerTitle", "처리 용량 줄이기");
  check("a linked action that is not ready cannot be turned on, with the reason", (await p.isDisabled("#promoModeBtn"))
    && /38건 더 필요[\s\S]*95%/.test(await p.textContent("#promoModeWhy")), await p.textContent("#promoModeActions"));
  await p.click("#fdaiDrawerClose");
  await p.locator("#govPromoFilters button", { hasText: "켤 수 있음" }).click();
  check("the filter shows only what can be turned on", (await p.locator("[data-promo-id]").count()) === 1);
  await p.click(`[data-promo-id="${TLS}"]`);
  await p.click("#promoModeBtn");
  check("turning on says that each change needs approval", (await p.innerText(FORM)).includes("한 건마다 승인이 필요합니다"));
  await p.keyboard.press("Escape");
  check("Escape closes only the form", await p.isVisible("#promoModeBtn"));
  check("details that hold an action are not called read-only", !/읽기 전용|조회 전용/.test(await p.innerText("#fdaiDrawerPanel")), await p.innerText("#fdaiDrawerPanel"));
  await p.click("#promoModeBtn");
  await answer(p, "충분함");
  await says(p, "#promoModeMessage", "실제 변경을 켰습니다");
  await p.click("#promoModeBtn");
  await answer(p, "취소");
  await says(p, "#promoModeMessage", "관찰 전용으로 되돌렸습니다");
  check("the open details follow the change", (await p.innerText("#fdaiDrawerMeta")).includes("켤 수 있음"), await p.innerText("#fdaiDrawerMeta"));
  check("both changes name the action and the mode", p.sent.map(([, b]) => `${b.action_type}:${b.mode}`).join() === `${TLS}:enforce,${TLS}:shadow`, JSON.stringify(p.sent));
  await close(p, "modes");
}

/** An owner may go ahead before the conditions are met. The form says what there is and what is skipped. */
async function early(browser, origin) {
  const state = controls();
  const change = (b) => Object.assign(state.actions.find((a) => a.action_type === b.action_type), { mode: b.mode, overridden: b.override === true,
    at_change: { decided: 12, accuracy: 0.75, shadow_days: 3 }, changed_by: "Kim", changed_at: "2026-01-02T00:00:00Z", reason: b.reason });
  const p = await open(browser, origin, { state, apply: change }, { query: "?item=ops.scale-in" });
  await p.click("#promoEarlyBtn");
  const form = await p.innerText(FORM);
  check("the form says what there is so far", /검토한 제안 12건\(최소 50건\)[\s\S]*75%[\s\S]*관찰 3일\(최소 14일\)/.test(form), form);
  check("the form says what is skipped and what stays", /건너뛰는 조건: [\s\S]*38건[\s\S]*11일/.test(form) && form.includes("안전장치는 그대로"), form);
  if (process.env.SHOT_DIR) await p.screenshot({ path: path.join(process.env.SHOT_DIR, "early-form.png") });
  await p.click(`${FORM} button[type=submit]`);
  await says(p, "#promoModeMessage", "조건이 차기 전에 실제 변경을 켰습니다");
  check("it is sent as an override, and a reason is not needed", JSON.stringify(p.sent) === JSON.stringify([["/action-mode",
    { action_type: "ops.scale-in", mode: "enforce", override: true, reason: "" }]]), JSON.stringify(p.sent));
  check("the details and the list keep the mark", (await p.innerText("#fdaiDrawerPanel")).includes("미리 켤 때의 기록")
    && (await p.innerText("#fdaiDrawerMeta")).includes("미리 켬") && (await p.innerText('[data-promo-id="ops.scale-in"]')).includes("미리 켬"), await p.innerText("#fdaiDrawerPanel"));
  if (process.env.SHOT_DIR) await p.screenshot({ path: path.join(process.env.SHOT_DIR, "early-on.png") });
  await p.click("#promoModeBtn");
  await p.click(`${FORM} button[type=submit]`);
  await says(p, "#promoModeMessage", "관찰 전용으로 되돌렸습니다");
  check("it can be taken back", p.sent[1][1].mode === "shadow" && !("override" in p.sent[1][1]) && !(await p.innerText("#fdaiDrawerMeta")).includes("미리 켬"));
  await p.click("#fdaiDrawerClose");
  await p.click('[data-promo-id="remediate.enable-rbac"]');
  check("what this version cannot perform has no such button", (await p.locator("#promoEarlyBtn").count()) === 0);
  await close(p, "early");
  const q = await open(browser, origin, { state: controls(), english: true }, { query: "?item=ops.scale-in", width: 390 });
  await q.click("#promoEarlyBtn");
  const text = await q.innerText(FORM);
  check("the form is complete in English", text.includes("Skipped conditions") && !HANGUL.test(text), text);
  if (process.env.SHOT_DIR) await q.screenshot({ path: path.join(process.env.SHOT_DIR, "early-en.png") });
  await close(q, "early in English");
}

/** FDAI took an action back after a change went wrong. The owner reads why before turning it on again. */
async function returned(browser, origin) {
  const back = { returned: { cause: "got_worse", resource_ref: "scope-1/resource-group/rg/providers/microsoft.compute/virtualmachines/vm-web", run_id: "run-1" },
    changed_by: "FDAI", changed_at: "2026-01-02T00:00:00Z", decided: 60, agreed: 20, accuracy: 20 / 60 };
  for (const english of [false, true]) {
    const state = controls();
    Object.assign(state.actions.find((a) => a.action_type === "ops.scale-in"), back);
    const p = await open(browser, origin, { state, english }, { query: "?item=ops.scale-in" });
    const row = await p.innerText('[data-promo-id="ops.scale-in"]');
    check("the list says that FDAI took it back, and why", english ? /got worse[\s\S]*returned/.test(row) : /나빠졌습니다[\s\S]*자동으로 되돌림/.test(row), row);
    const panel = await p.innerText("#fdaiDrawerPanel");
    check("the details name the cause and the resource", panel.includes("vm-web") && panel.includes(english ? "got worse" : "나빠졌습니다"), panel);
    await p.click("#promoEarlyBtn");
    const form = await p.innerText(FORM);
    check("the form repeats the cause before it is turned on", form.includes("vm-web") && form.includes(english ? "went wrong" : "변경이 잘못되어"), form);
    check("the form says that people often disagreed", form.includes(english ? "40 of 60" : "60건 중 40건을 거절"), form);
    if (english) check("the returned action is complete in English", !HANGUL.test(form), form);
    if (process.env.SHOT_DIR) await p.screenshot({ path: path.join(process.env.SHOT_DIR, `returned-${english ? "en" : "ko"}.png`) });
    await close(p, "returned");
  }
  const p = await open(browser, origin, { state: controls() }, { query: "?item=ops.scale-in" });
  await p.click("#promoEarlyBtn");
  check("too few reviews are not called disagreement", !(await p.innerText(FORM)).includes("동의하지 않았습니다"));
  await close(p, "not returned");
}

async function eventsAndDrafts(browser, origin) {
  const state = controls();
  const p = await open(browser, origin, { state, apply: (b) => { if (b.candidate_id) state.drafts = []; else state.failed_events = 0; } });
  check("text from data is never markup", !(await p.evaluate(() => window.injected)) && (await p.locator("#actDrafts img").count()) === 0);
  await p.click("#actRedriveBtn");
  await says(p, "#actFailedMessage", "3건을 다시 처리합니다");
  await p.locator("#actDraftList button").first().click();
  check("a draft needs an action first", (await p.innerText("#actDraftsMessage")).includes("먼저 고르세요") && p.sent.length === 1);
  await p.selectOption("#actDraftList select", TLS);
  await p.locator("#actDraftList button").first().click();
  await answer(p, "맞음");
  await says(p, "#actDraftsMessage", "규칙으로 사용합니다");
  check("the draft is sent with the chosen action", JSON.stringify(p.sent[1]) === JSON.stringify(["/rule-draft", { candidate_id: "c1", decision: "use", action_type: TLS, reason: "맞음" }]), JSON.stringify(p.sent[1]));
  await close(p, "events and drafts");
}

async function learnedRules(browser, origin) {
  const state = controls();
  const p = await open(browser, origin, { state, apply: () => { state.learned_rules = []; } });
  const text = await p.innerText("#actLearned");
  check("a learned rule says what it changed", /tls\.old[\s\S]*더 이상 제안하지 않습니다/.test(text), text);
  await p.locator("#actLearnedList button").first().click();
  await answer(p, "담당 팀이 바뀜");
  await says(p, "#actLearnedMessage", "규칙을 껐습니다");
  check("the rule is turned off once with its reason", JSON.stringify(p.sent) === JSON.stringify([["/rule-withdraw", { id: "active:tls.old|x", reason: "담당 팀이 바뀜" }]]), JSON.stringify(p.sent));
  await close(p, "learned rules");
}

async function budgets(browser, origin) {
  const state = controls();
  const p = await open(browser, origin, { state, apply: (body) => { state.budgets[0].monthly = body.monthly; } });
  const text = await p.innerText("#actBudgetList");
  check("a budget says what the month will cost", /scope-a[\s\S]*예산 없음[\s\S]*월말 예상[\s\S]*scope-b[\s\S]*초과 예상[\s\S]*₩100,000/.test(text), text);
  await p.click("#actBudgetBtn0");
  await p.locator("#actBudgetList input[type=number]").fill("-1");
  await answer(p, "분기 계획");
  check("a negative amount is not sent", p.sent.length === 0, JSON.stringify(p.sent));
  await p.locator("#actBudgetList input[type=number]").fill("50.5");
  await answer(p, "분기 계획");
  await says(p, "#actBudgetMessage", "예산을 저장했습니다");
  check("the budget is sent once with its reason", JSON.stringify(p.sent) === JSON.stringify([["/budget", { scope: "scope-a", currency: "USD", monthly: 50.5, reason: "분기 계획" }]]), JSON.stringify(p.sent));
  check("the button has the focus again", (await focus(p)) === "actBudgetBtn0");
  await close(p, "budgets");
}

async function objectives(browser, origin) {
  const state = controls();
  const p = await open(browser, origin, { state, apply: (body) => { state.objectives[0].target = body.target; } });
  const text = await p.innerText("#actObjectiveList");
  check("a service says what it reached and what is left", /web-a[\s\S]*목표 없음[\s\S]*99\.95%[\s\S]*web-b[\s\S]*다 씀[\s\S]*남은 허용 오류 없음/.test(text), text);
  check("a service without measurements never looks healthy", /web-c[\s\S]*측정값 없음[\s\S]*판단할 수 없습니다/.test(text), text);
  check("a backup says how old it is", /vm-old[\s\S]*너무 오래됨[\s\S]*30시간 전[\s\S]*최대 24시간 손실 허용[\s\S]*vm-none[\s\S]*목표 없음[\s\S]*복구 지점 없음/.test(text), text);
  await p.click("#actObjectiveBtn0");
  await p.locator("#actObjectiveList input[type=number]").fill("100");
  await answer(p, "고객 약속");
  check("an objective without any allowed error is not sent", p.sent.length === 0, JSON.stringify(p.sent));
  await p.locator("#actObjectiveList input[type=number]").fill("99.9");
  await answer(p, "고객 약속");
  await says(p, "#actObjectiveMessage", "목표를 저장했습니다");
  check("the objective is sent once with its reason", JSON.stringify(p.sent) === JSON.stringify([["/objective", { resource_ref: "/s/web-a", target: 99.9, reason: "고객 약속" }]]), JSON.stringify(p.sent));
  check("the button has the focus again", (await focus(p)) === "actObjectiveBtn0");
  await p.click("#actObjectiveBtn4");
  await p.locator("#actObjectiveList input[type=number]").fill("24");
  await answer(p, "복구 약속");
  await p.waitForFunction(() => !document.querySelector("#actObjectiveList form, #actObjectiveList [data-act-form]"));
  check("a recovery objective says what it measures", JSON.stringify(p.sent[1]) === JSON.stringify(["/objective", { resource_ref: "/s/vm-none", target: 24, measure: "recovery_point", reason: "복구 약속" }]), JSON.stringify(p.sent));
  check("a slow service says how slow it is", /web-slow[\s\S]*대부분의 응답이 느림[\s\S]*2\.35초[\s\S]*목표 1초 이내[\s\S]*41\.5%[\s\S]*web-new[\s\S]*목표 없음[\s\S]*180 ms/.test(text), text);
  await p.click("#actObjectiveBtn6");
  await p.locator("#actObjectiveList input[type=number]").fill("5");
  await answer(p, "응답 약속");
  check("a response time that no service reaches is not sent", p.sent.length === 2, JSON.stringify(p.sent));
  await p.locator("#actObjectiveList input[type=number]").fill("800");
  await answer(p, "응답 약속");
  await p.waitForFunction(() => !document.querySelector("#actObjectiveList form, #actObjectiveList [data-act-form]"));
  check("a response time objective says what it measures", JSON.stringify(p.sent[2]) === JSON.stringify(["/objective", { resource_ref: "/s/web-new", target: 800, measure: "response_time", reason: "응답 약속" }]), JSON.stringify(p.sent));
  check("a recovery time says what still goes on", /db-late[\s\S]*복구가 늦어지는 중[\s\S]*5\.2시간째 진행 중[\s\S]*4시간 안에 복구[\s\S]*db-calm[\s\S]*목표 없음[\s\S]*진행 중인 인시던트 없음[\s\S]*2건[\s\S]*30분/.test(text), text);
  await p.click("#actObjectiveBtn8");
  await p.locator("#actObjectiveList input[type=number]").fill("0.5");
  await answer(p, "복구 약속");
  await p.waitForFunction(() => !document.querySelector("#actObjectiveList form, #actObjectiveList [data-act-form]"));
  check("a recovery time objective says what it measures", JSON.stringify(p.sent[3]) === JSON.stringify(["/objective", { resource_ref: "/s/db-calm", target: 0.5, measure: "recovery_time", reason: "복구 약속" }]), JSON.stringify(p.sent));
  await close(p, "objectives");
}

async function whatIf(browser, origin) {
  const fx = { state: controls(), compared: COMPARED };
  const p = await open(browser, origin, fx);
  const see = p.locator("#actDraftList button", { hasText: "무엇이 달라지는지" });
  await see.click();
  check("a comparison needs an action first", (await p.innerText("#actDraftsMessage")).includes("먼저 고르세요") && p.sent.length === 0);
  await p.selectOption("#actDraftList select", TLS);
  await see.click();
  await p.waitForSelector(".act-compare");
  check("the comparison is asked for the rule and the action", JSON.stringify(p.sent) === JSON.stringify([["/what-if", { rule_id: fx.state.drafts[0].rule_id, action_type: TLS }]]), JSON.stringify(p.sent));
  const rows = await p.locator(".act-compare tbody tr").evaluateAll((all) => all.map((r) => [...r.children].map((c) => c.textContent).join("|")).join("/"));
  check("now and then stand side by side", rows === "제안하지 않음|7|0/사람에게 승인을 요청함|0|5/규칙상 승인이 필요 없음|0|2", rows);
  const text = await p.innerText("#actDraftList");
  check("it says that nothing changes and that people still approve", /7건[\s\S]*아무것도 바꾸지 않습니다[\s\S]*사람이 승인해야/.test(text), text);
  await p.selectOption("#actDraftList select", "ops.scale-in");
  check("another action clears the numbers", (await p.locator(".act-compare").count()) === 0);
  fx.compared = { now: COMPARED.now, then: COMPARED.now };
  await see.click();
  await says(p, "#actDraftList", "달라지지 않습니다");
  fx.compared = { now: { verdicts: 0 }, then: { verdicts: 0 } };
  await see.click();
  await says(p, "#actDraftList", "비교할 내용이 없습니다");
  fx.refuse = [403, { error: "insufficient_operator_role" }];
  await see.click();
  await says(p, "#actDraftList", "권한이 없습니다");
  await close(p, "what if");
}

async function schedules(browser, origin) {
  const fx = { state: controls({ drafts: [] }), python: python(), apply: (b) => { fx.python.schedules.find((s) => s.schedule_id === b.schedule_id).enabled = b.enabled; } };
  const p = await open(browser, origin, fx);
  await says(p, "#actPythonList", "nightly");
  const [first, second] = await p.locator("#actPythonList > li").allInnerTexts();
  check("a schedule shows its machine, time, task and last request", /예약됨[\s\S]*vm-a[\s\S]*매일 02:30 \(UTC\)[\s\S]*disk-check@1\.0\.0\s[\s\S]*2026년 1월 2일 11:30/.test(first), first);
  check("the time of saving is not shown as a run", /멈춤[\s\S]*매주 월요일 09:00 \(UTC\)[\s\S]*아직 없음/.test(second), second);
  check("a reason from data is never markup", !(await p.evaluate(() => window.injected)));
  check("the card says that a person approves and that times are UTC", /사람이 승인해야[\s\S]*UTC/.test(await p.innerText("#actPythonDesc")));
  await p.click("#actPython-nightly");
  check("stopping says what goes on", (await p.innerText(FORM)).includes("이미 승인을 기다리거나 실행 중인 작업은 멈추지 않습니다"));
  await answer(p, "");
  await says(p, "#actPythonMessage", "'nightly' 예약을 멈췄습니다");
  check("the stopped schedule is sent whole", JSON.stringify(p.sent) === JSON.stringify([["/python-schedule",
    { schedule_id: "nightly", cron: "30 2 * * *", artifact_ref: REF, resource_ref: VM, enabled: false, reason: "" }]]), JSON.stringify(p.sent));
  check("the focus returns to the button, which starts it again", (await focus(p)) === "actPython-nightly" && (await p.innerText("#actPython-nightly")) === "다시 시작");
  await p.click("#actPython-weekly");
  await answer(p, "짧음");
  check("starting a schedule needs a reason of 10 characters", (await p.innerText(FORM)).includes("10자 이상") && p.sent.length === 1);
  fx.refuse = [404, { error: "unknown_machine", message: "English" }];
  await answer(p, "다시 확인을 시작합니다");
  await says(p, `${FORM} > [role=alert]`, "이 가상 머신이 없습니다");
  await close(p, "schedules");
}

async function storeAndPlan(browser, origin) {
  const fx = { state: controls(), python: { tasks: [], schedules: [], time_zone: "UTC" }, machines: [
    { id: VM, name: "vm-a", resource_group: "rg-a" }, { id: `${VM}/extensions/x`, name: "x", resource_group: "rg-a" },
  ] };
  const p = await open(browser, origin, fx);
  const field = (label) => p.locator(FORM).getByLabel(label, { exact: true });
  await p.waitForSelector("#actPythonStore");
  check("nothing can be planned before a task is stored", (await p.isDisabled("#actPythonPlan")) && (await p.innerText("#actPython")).includes("먼저 작업을 저장하세요"));
  check("a mode that only observes is said", (await p.innerText("#actPythonNote")).includes("예약된 작업이 없습니다"));
  await p.click("#actPythonStore");
  check("storing says that a version never changes", (await p.innerText(FORM)).includes("저장한 버전의 내용은 바뀌지 않습니다"));
  check("the first field has the focus", await field("작업 ID").evaluate((n) => n === document.activeElement));
  await field("작업 ID").fill("Disk");
  await field("시간 제한(초)").fill("5");
  await p.click(`${FORM} button[type=submit]`);
  const wrong = await p.locator(`${FORM} [aria-invalid=true]`).count();
  check("each mistake is named at its field", wrong === 3 && p.sent.length === 0 && (await field("작업 ID").evaluate((n) => n === document.activeElement)), wrong);
  await field("작업 ID").fill("disk-check");
  await field("시간 제한(초)").fill("60");
  await field("파일 내용").fill("가".repeat(22000));
  await answer(p, "디스크 확인");
  check("the size is counted in bytes", (await p.innerText(FORM)).includes("64KB보다 큽니다") && p.sent.length === 0);
  await field("파일 내용").fill("print('hi')\n");
  await p.keyboard.press("Escape");
  await p.click("#actPythonStore");
  check("closing the form by accident keeps what was typed", (await field("파일 내용").inputValue()) === "print('hi')\n");
  fx.refuse = [409, { error: "task_version_exists" }];
  await answer(p, "디스크 확인");
  await says(p, `${FORM} > [role=alert]`, "새 버전을 입력하세요");
  fx.refuse = null;
  fx.apply = () => { fx.python.tasks = python().tasks; };
  await p.click(`${FORM} button[type=submit]`);
  await says(p, "#actPythonMessage", "작업을 저장했습니다");
  const task = { task_id: "disk-check", version: "1.0.0", entrypoint: "main.py", files: { "main.py": "print('hi')\n" }, timeout_seconds: 60 };
  check("the task is sent with its file", JSON.stringify(p.sent.at(-1)) === JSON.stringify(["/python-tasks", { task, reason: "디스크 확인" }]), JSON.stringify(p.sent.at(-1)));

  await p.click("#actPythonPlan");
  check("planning says what cannot be undone", /사람이 승인해야[\s\S]*되돌릴 수 없습니다/.test(await p.innerText(FORM)));
  await p.waitForFunction((id) => document.querySelector(`[data-act-form] option[value="${id}"]`), VM);
  check("only virtual machines are offered", (await field("가상 머신").locator("option").count()) === 3);
  await field("예약 이름").fill("nightly");
  await field("저장한 작업").selectOption(REF);
  await field("가상 머신").selectOption("other");
  await field("가상 머신 ID").fill("vm-a");
  await field("시각 (cron, UTC)").fill("61 2 * * *");
  await answer(p, "매일 밤 디스크를 확인합니다");
  const text = await p.innerText(FORM);
  check("a wrong ID and time are named", text.includes("가상 머신의 ID가 아닙니다") && text.includes("다섯 칸") && !text.includes("지금 값"), text);
  await field("가상 머신").selectOption(VM);
  check("the ID field goes away with a choice from the list", !(await field("가상 머신 ID").isVisible()));
  await field("시각 (cron, UTC)").fill("0 9 * * 1-5");
  check("the time is read back in words", (await p.innerText(FORM)).includes("평일 09:00 (UTC)"));
  fx.apply = () => { fx.python.schedules = python().schedules; };
  await p.click(`${FORM} button[type=submit]`);
  await says(p, "#actPythonMessage", "실행을 예약했습니다");
  check("the plan is sent", JSON.stringify(p.sent.at(-1)) === JSON.stringify(["/python-schedule",
    { schedule_id: "nightly", artifact_ref: REF, cron: "0 9 * * 1-5", enabled: true, resource_ref: VM, reason: "매일 밤 디스크를 확인합니다" }]), JSON.stringify(p.sent.at(-1)));
  await p.click("#actPythonPlan");
  await field("예약 이름").fill("nightly");
  await answer(p, "매일 밤 디스크를 확인합니다");
  check("a schedule is never replaced by a new one with its name", (await p.innerText(FORM)).includes("같은 이름의 예약이 이미 있습니다"));
  await close(p, "store and plan");
}

async function refusals(browser, origin) {
  const answers = [
    [403, "owner_role_required", "소유자(Owner) 역할"], [401, "operator_authentication_required", "다시 로그인"],
    [409, "not_enough_shadow_evidence", "아직 부족"], [409, "no_executor_for_action", "실행하는 기능이 없어"],
  ];
  for (const [status, error, text] of answers) {
    const p = await open(browser, origin, { state: controls(), refuse: [status, { error, message: "English" }] });
    await p.click(`[data-promo-id="${TLS}"]`);
    await p.click("#promoModeBtn");
    await answer(p, "이유");
    await says(p, `${FORM} [role=alert]`, text);
    check(`${error}: the reason stays`, (await p.inputValue(`${FORM} textarea`)) === "이유");
    await close(p, error);
  }
}

async function noState(browser, origin) {
  const stored = { measurement_state: "measured", data: { rows: [{ action_type_name: TLS, min_shadow_samples: 1, samples_collected: 9 }], audit_history: [
    { created_at: "2026-01-02T00:00:00Z", action_kind: "governance.action_mode_enforce", target: TLS, actor: "Kim", detail: "enough" },
    { created_at: "2026-01-01T00:00:00Z", action_kind: "governance.changes_stopped", target: "governance.changes_stopped", actor: "Lee", detail: "outage" },
  ] } };
  const fx = { down: "core_unreachable", stored };
  const p = await open(browser, origin, fx);
  await p.waitForSelector("[data-promo-id]");
  check("without Core no state and no button is shown", (await p.locator("#actStopBtn, #promoModeBtn").count()) === 0
    && (await p.getAttribute("[data-promo-id]", "data-promo-state")) === "unknown", await p.innerText("#actStopCard"));
  check("without Core no number is shown", !/\d+\/\d+/.test(await p.innerText("#govPromoList")), await p.innerText("#govPromoList"));
  const history = await p.locator("#promoAuditHistory").textContent();
  check("the history says what changed, by whom and why", /HTTPS와 TLS 보안 연결만 허용.*실제 변경 켬 · Kim · enough.*모든 변경 중지.*Lee · outage/.test(history), history);
  check("without Core no schedule and no button is shown", (await p.locator("#actPythonStore, #actPythonList li").count()) === 0
    && (await p.innerText("#actPythonNote")).includes("연결할 수 없거나"), await p.innerText("#actPython"));
  fx.python = python();
  fx.state = controls({ executor_connected: false, failed_events: 0, drafts: [] });
  await p.click("#actStopState button");
  await p.waitForSelector("#actStopBtn");
  await p.waitForSelector("#actPythonStore");
  check("the retry reads the schedules too, and says that nothing can run", (await p.innerText("#actPythonNote")).includes("서비스가 연결되어 있지 않아"));
  check("a missing executor is said", (await p.innerText("#actStopCard")).includes("승인한 변경도 실행되지 않습니다"));
  check("nothing to retry or decide is not shown", !(await p.isVisible("#actFailed")) && !(await p.isVisible("#actDrafts")));
  await close(p, "no state");
}

/** The stored list has the same numbers as Core, so it still says what each action does. */
async function storedState(browser, origin) {
  const row = (action_type_name, extra) => ({ action_type_name, current_mode: "shadow", ready: false, executable: true, sample_count: 12, agreed_count: 9, accuracy: 0.75, shadow_days: 3, min_shadow_samples: 50, min_accuracy: 0.95, min_shadow_days: 14, ...extra });
  const fx = { down: "core_unreachable", stored: { measurement_state: "measured", data: { rows: [row(TLS), row("ops.start-vm", { current_mode: "enforce" }),
    row("governance.retire-rule", { executable: false, outlook: { plan: "elsewhere", screen: "/governance/rules", ko: "스위치로 끕니다.", en: "Turned off with a switch." } }),
    row("remediate.rotate-secret", { executable: false, outlook: { plan: "planned", screen: "", ko: "절차가 먼저 필요합니다.", en: "It needs a procedure first." } })], audit_history: [] } } };
  const p = await open(browser, origin, fx, { query: `?item=${TLS}` });
  await says(p, "#fdaiDrawerTitle", "HTTPS와 TLS 보안 연결만 허용");
  check("a link opens its details without Core", /12건 \/ 최소 50건/.test(await p.innerText("#fdaiDrawerPanel")), await p.innerText("#fdaiDrawerPanel"));
  check("without Core the details say why nothing can be changed", (await p.innerText("#promoModeNote")).includes("바꿀 수 없습니다") && (await p.locator("#promoModeBtn").count()) === 0);
  await p.click("#fdaiDrawerClose");
  const states = await p.locator("[data-promo-id]").evaluateAll((all) => all.map((n) => n.dataset.promoState).join());
  check("the stored state is shown", states === "on,watch,unsupported,unsupported", states);
  check("an action that FDAI does not perform says what happens to it", /절차가 먼저 필요합니다[\s\S]*예정/.test(await p.innerText('[data-promo-id="remediate.rotate-secret"]')), await p.innerText("#govPromoList"));
  await p.locator("#govPromoFilters button", { hasText: "FDAI가 실행하지 않음" }).click();
  check("the filter shows what FDAI does not perform", (await p.locator("[data-promo-id]").count()) === 2);
  await p.click('[data-promo-id="governance.retire-rule"]');
  check("its details lead to the screen that does it", /스위치로 끕니다[\s\S]*운영 규칙 열기/.test(await p.innerText("#fdaiDrawerPanel"))
    && (await p.locator('#fdaiDrawerPanel a[href*="/governance/rules"]').count()) === 1, await p.innerText("#fdaiDrawerPanel"));
  await p.click("#fdaiDrawerClose");
  await p.locator("#govPromoFilters button").first().click();
  check("the list says that it is a record and offers a retry", /저장된 기록[\s\S]*다시/.test(await p.innerText("#govPromoNotice")), await p.innerText("#govPromoNotice"));
  fx.state = controls();
  await p.locator("#govPromoNotice button").click();
  await p.waitForSelector("#actStopBtn");
  check("the retry removes the notice", (await p.innerText("#govPromoNotice")) === "" && (await p.locator("[data-promo-id]").count()) === 6);
  await close(p, "stored state");
}

async function englishAndNarrow(browser, origin) {
  const fx = { state: controls(), python: python(), machines: [{ id: VM, name: "vm-a", resource_group: "rg-a" }], compared: COMPARED, english: true };
  const p = await open(browser, origin, fx, { width: 390 });
  await p.waitForSelector("#actPythonStore");
  const fits = () => p.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth);
  await p.click("#actStopBtn");
  const panel = await p.innerText('[data-panel-id="promotion-gates"]');
  check("the English page has no Korean", !HANGUL.test(panel), panel.match(/.*[\uAC00-\uD7A3].*/)?.[0]);
  check("the page fits 390 px", await fits());
  check("every state label stays on one line at 390 px", await p.$$eval(".gc-act > .cs-badge", (all) => all.length > 0 && all.every((one) => one.getBoundingClientRect().height < 32)));
  await p.keyboard.press("Escape");
  await p.selectOption("#actDraftList select", TLS);
  await p.locator("#actDraftList button").nth(1).click();
  await p.waitForSelector(".act-compare");
  for (const button of ["#actPythonStore", "#actPythonPlan", "#actPython-nightly", "#actPython-weekly"]) {
    await p.click(button);
    await p.click(`${FORM} button[type=submit]`);
    const text = await p.locator("#actDrafts, #actPython").evaluateAll((all) => all.map((n) => n.innerText).join("\n"));
    check(`${button} in English has no Korean and fits`, !HANGUL.test(text) && (await fits()), text.match(/.*[\uAC00-\uD7A3].*/)?.[0]);
    await p.keyboard.press("Escape");
  }
  await p.click(`[data-promo-id="${TLS}"]`);
  await p.click("#promoModeBtn");
  const detail = await p.innerText("#fdaiDrawerPanel");
  check("the English detail has no Korean", !HANGUL.test(detail), detail.match(/.*[\uAC00-\uD7A3].*/)?.[0]);
  check("the detail fits 390 px", await fits());
  fx.python.schedules[1].reason = "디스크를 확인합니다";
  fx.state.kill_switch = { stopped: true, actor: "Kim", reason: "장애 대응", changed_at: "2026-01-02T00:00:00Z" };
  await p.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
  await says(p, "#actPythonList", "디스크를 확인합니다 (Kim)");
  await says(p, "#actStopCard", "Reason: 장애 대응");
  await p.waitForTimeout(500);
  check("a reason in another language stays as it was written", (await p.innerText("#actPythonList")).includes("디스크를 확인합니다 (Kim)")
    && (await p.innerText("#actStopCard")).includes("Reason: 장애 대응"), await p.innerText("#actPythonList"));
  await close(p, "English");
}

async function main() {
  let playwright;
  try {
    playwright = require(path.join(ROOT, "../console/node_modules/playwright"));
  } catch {
    try {
      playwright = require("playwright");
    } catch {
      console.error("needs-infrastructure: playwright is not installed");
      process.exit(2);
    }
  }
  const server = http.createServer(serve);
  await new Promise((done) => { server.listen(0, "127.0.0.1", done); });
  const origin = `http://127.0.0.1:${server.address().port}`;
  let browser;
  try {
    browser = await playwright.chromium.launch();
  } catch (err) {
    console.error(`needs-infrastructure: ${err.message}`);
    process.exit(2);
  }
  // Each scenario has its own page, so four of them run at the same time.
  const waiting = [stopAndAllow, refresh, modes, early, returned, eventsAndDrafts, learnedRules, budgets, objectives, whatIf, schedules, storeAndPlan, refusals, noState, storedState, englishAndNarrow];
  const work = async () => {
    for (let scenario = waiting.shift(); scenario; scenario = waiting.shift()) {
      await scenario(browser, origin).catch((err) => failures.push(`${scenario.name}: ${err.message}`));
    }
  };
  await Promise.all([work(), work(), work(), work()]);
  await browser.close();
  server.close();
  console.log(`${passed} passed, ${failures.length} failed`);
  failures.forEach((f) => console.error(`FAIL ${f}`));
  process.exit(failures.length ? 1 : 0);
}
main();
