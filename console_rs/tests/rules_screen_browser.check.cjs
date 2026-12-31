// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check of the operating rules screen: shipped shell, CSS and scripts against a small
// estate that answers from here. Every change is caught and never leaves this process.
//
// Run: node console_rs/tests/rules_screen_browser.check.cjs
// Exit codes: 0 = passed, 1 = failed, 2 = Playwright or its browser is missing.
const assert = require("node:assert/strict");
const { fewAtOnce, loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");

const HANGUL = /[가-힣]/;
const EVIL = '<img src=x onerror="window.__xss=1">';
const vault = (n) => ({ id: `scope-1/resource-group/rg-1/providers/microsoft.keyvault/vaults/kv-${n}`, name: `kv-${n}`, type: "secret-store", group: "rg-1" });
const rule = (id, more) => ({ id, title_ko: `${id} 규칙`, title_en: `${id} rule`, type: "secret-store", source: "fdai", severity: "medium", detect_only: true, exemption_allowed: true, on: true, judged: true, violated: 0, checked: 3, at_ms: Date.now() - 60000, ...more });
const cve = (n) => ({ cve_id: `CVE-2026-${1000 + n}`, title: `CVE ${n}`, title_en: `CVE ${n}`, severity: n ? "medium" : "critical", priority_tier: n ? "P2" : "P0", primary_product_name: `shop · library-${n % 5}@1`, runtime_detected: true });
const CVES = Array.from({ length: 350 }, (_, n) => cve(n));
const REFERENCE = Array.from({ length: 1200 }, (_, n) => [`azure-builtin.${n}`, `Reference rule number ${n}`, "", "microsoft.keyvault.vaults", "azure_policy", "medium"]);
const control = (id, assessment_state, more) => ({ id, control_id: id, framework: "mcsb", title_ko: `${id} 통제`, title_en: `Control ${id}`, assessment_state, choices: [], rule_ids: [], ...more });
const CONTROLS = [control("C-1", "auto_violated"), control("C-2", "auto_compliant"), control("C-3", "operator_interviewed", { satisfaction: "violated", interview: { selected_choices: ["planned_remediation"] } }), control("C-4", "interview_required")];
const MITRE = { id: "fdai.mon.al-24", section: "activity_log", group: "guard", tier: "core", title_en: "Backup protection removed", title_ko: "백업 보호 해제", priority: "high", azure_operations: ["Microsoft.RecoveryServices/vaults/delete"], data_sources: ["AzureActivity"], criteria_ko: "백업을 끄면 알립니다.", criteria_en: "It alerts when a backup is turned off.", risk_ko: "지운 백업은 되살릴 수 없습니다.", risk_en: "A deleted backup cannot be restored.", rollout_mode: "shadow", mitre_techniques: ["T1490"], existing_det_refs: ["DET-075"], detections: [] };

const azureVm = (n, cves) => ({ id: `/subscriptions/s-1/resourceGroups/rg-1/providers/Microsoft.Compute/virtualMachines/vm-${n}`, name: `vm-${n}`, type: "compute.vm", group: "rg-1", internet: n === 1, cves });
const fix = (id, kind, name, cves, more) => ({ id, kind, name, ecosystem: "", from: [], to: "", cves, used: [], files: [], packages: [], fix_state: "unknown", ...more });
const place = (id, kind, name, more) => ({ id, kind, name, repo: name, resource_type: "", observed_at: new Date(Date.now() - 3600000).toISOString(), stale: false, internet: false, next_check_at: "", recheck: kind === "azure" ? "provider" : "schedule_off", running_known: kind === "image", running_on: kind === "image" ? [] : null, can_check: false, resource_count: 0, open_count: 0, resources: [], ...more });
const FLAWS = Object.fromEntries(Array.from({ length: 20 }, (_, n) => [`CVE-2026-${1000 + n}`, { severity: n ? "medium" : "critical", cvss: 5, tier: n ? "P2" : "P0", due_days: n ? 30 : 3, severity_source: "cvss", exploited: !n }]));
const flaw = (from, to) => Object.keys(FLAWS).slice(from, to);
const PLACES = () => ({ measurement_status: "measured", total: 20, cves: FLAWS, unmaintained: [], unconfirmed: 7, deadline_days: { P0: 3, P1: 14, P2: 30, P3: 90 }, azure_read: true, checked: true, places: [
  place("azure:compute.vm", "azure", "compute.vm", { resource_type: "compute.vm", count: 14, internet: true, resource_count: 2, open_count: 1, resources: [azureVm(1, flaw(0, 13)), azureVm(2, flaw(12, 14))], fixes: [fix("azure:compute.vm:azure", "azure", "", flaw(0, 14))] }),
  place("image:reg/base:1", "image", "reg/base:1", { repo: "images", count: 5, can_check: true, fixes: [
    fix("image:reg/base:1:base:", "base", "", flaw(14, 17), { packages: [{ name: EVIL, version: "1", cves: flaw(14, 16) }, { name: "zlib", version: "2", cves: flaw(16, 17) }] }),
    fix("image:reg/base:1:package:pip", "package", "pip", flaw(17, 19), { ecosystem: "pip", from: ["24.2"], to: "26.2.0", fix_state: "fixed", files: [{ path: "image/pip", count: 2 }] }),
  ] }),
  place("repository:shop", "repository", "shop", { count: 1, stale: true, recheck: "no_source", fixes: [fix("repository:shop:package:x", "package", "x; rm -rf /", flaw(19, 20), { ecosystem: "pip", files: [{ path: "a.txt", count: 1 }] })] }),
] });

/** A fresh estate for each page, so that no scenario sees the changes of another one. */
function estate() {
  const rules = [
    rule("sub-shield.ap-02", { source: "subscription-shield", severity: "critical", violated: 2, title_ko: "핵심 자산 삭제 방지", title_en: "Critical assets need delete protection" }),
    rule("secret-store.evil", { severity: "high", violated: 1, title_ko: EVIL, title_en: EVIL }),
    rule("secret-store.fine"), rule("secret-store.waiting", { judged: false }),
  ];
  const alert = (n, more) => ({ alert_id: `a-${n}`, severity: "high", category: MITRE.id, controls: [MITRE.id], resource: `/subscriptions/s-1/resourceGroups/rg-1/providers/Microsoft.RecoveryServices/vaults/rsv-${n}`, observation: `[actor=operator@example.com]`, detected_at: new Date(Date.now() - n * 60000).toISOString(), ...more });
  return { alerts: [alert(1, { severity: "critical" }), alert(2, { target_deleted: true }), alert(3, { target_deleted: true })], rules, hits: { "sub-shield.ap-02": [vault(1), vault(2)], "secret-store.evil": [vault(3)] }, places: PLACES(), changes: [], exemptions: [], writes: [], asked: [], refuse: null, held: {}, broken: new Set() };
}
function answer(world, path, q) {
  const page = (list) => list.slice(Number(q.get("offset") || 0), Number(q.get("offset") || 0) + Number(q.get("limit") || 50));
  const GOV = "/api/v1/governance/";
  switch (path) {
    case `${GOV}rules/index`: return { scope: null, checked_at_ms: Date.now() - 60000, named_per_rule: 200, rules: world.rules, hits: world.hits, findings: [], rechecks: world.rechecks || {} };
    case `${GOV}rules/reference`: return { columns: [], rows: REFERENCE };
    case `${GOV}rules/changes`: return { changes: world.changes, has_more: false, cursor: null };
    case `${GOV}exemptions`: return { exemptions: world.exemptions };
    case `${GOV}security/cves`: {
      if (Number(q.get("limit")) > 300) return null;
      const list = q.get("runtime_only") ? CVES : CVES.concat(cve(9000));
      return { cves: page(list), live_feed_sync: { synced_at_unix: Math.round(Date.now() / 1000) - 7200, auto_sync_secs: 21600 }, summary: { filtered_total: list.length, msrc_total_cves: 14427 } };
    }
    case `${GOV}security/places`: return world.places;
    case `${GOV}security/services`: return world.services || null;
    case `${GOV}frameworks/summary`: return { frameworks: [{ key: "mcsb", title_ko: "MCSB", title_en: "MCSB", total: 4, auto_violated: 1, auto_compliant: 1, operator_interviewed: 1, interview_satisfied: 0, interview_not_applicable: 0, interview_required: 1, awaiting_evidence: 0, not_in_scope: 0 }] };
    case `${GOV}frameworks`: return { controls: page(CONTROLS), counts: { mcsb: 4 }, total: 4, filtered_total: 4 };
    case `${GOV}mandatory-controls`: return { controls: [MITRE] };
    case `${GOV}interviews/queue`: return { open_count: world.questions?.length || 0, items: world.questions || [] };
    case "/api/v1/advisor/recommendations": return { items: world.advice || [] };
    case "/api/v1/operations/alerts/urgent": return { alerts: world.alerts.filter((a) => a.severity === "critical"), watch_alerts: world.alerts.filter((a) => a.severity === "high"), more: false };
    default: return null;
  }
}

async function open(browser, origin, { query = "", world = estate(), locale = "ko-KR", viewport = { width: 1440, height: 900 }, held = [] } = {}) {
  const context = await browser.newContext({ viewport, locale });
  const page = await context.newPage();
  page.setDefaultTimeout(10000);
  page.setDefaultNavigationTimeout(45000);
  Object.assign(page, { errors: [], world, release: {} });
  page.on("pageerror", (e) => page.errors.push(e.message));
  page.on("dialog", (d) => { page.errors.push(`dialog: ${d.message()}`); d.dismiss(); });
  const gates = Object.fromEntries(held.map((path) => [path, new Promise((resolve) => { page.release[path] = resolve; })]));
  await page.route((u) => /^\/api\/v1\/(governance|advisor|operations)\//.test(u.pathname), async (route) => {
    const request = route.request(), url = new URL(request.url()), path = decodeURIComponent(url.pathname);
    const send = (status, json) => route.fulfill({ status, json }).catch(() => {});
    if (request.method() !== "GET") {
      const body = request.postDataJSON(), name = path.match(/rules\/(.+)\/activation$/)?.[1];
      world.writes.push({ method: request.method(), path, body });
      if (world.refuse) return send(world.refuse.status, { error: { code: world.refuse.code } });
      if (name) { world.rules.find((r) => r.id === name).on = body.enabled; world.changes.unshift({ at_ms: Date.now(), rule_id: name, before: !body.enabled, after: body.enabled, actor_id: "id-1", actor_name: "operator@example.com" }); }
      if (body?.alert_ids) {
        world.alerts = world.alerts.filter((a) => !body.alert_ids.includes(a.alert_id));
        return send(200, { acknowledged: true, acknowledged_count: body.alert_ids.length, already_handled_count: 0 });
      }
      const asked = path.match(/rules\/(.+)\/request-verify$/)?.[1];
      if (asked) {
        (world.rechecks ||= {})[asked] = { state: "waiting", requested_at: new Date().toISOString() };
        return send(200, { persisted: true, data: { recheck: world.rechecks[asked] } });
      }
      if (path.endsWith("/exemptions")) world.exemptions.push({ ...body, status: "active" });
      return send(200, { data: { persisted: true } });
    }
    world.asked.push(url.pathname + url.search);
    const end = path.split("/").pop();
    if (gates[end]) await gates[end];
    if (world.broken.has(end)) return send(503, { error: "test" });
    const followed = path.match(/rules\/(.+)\/request-verify$/)?.[1];
    if (followed && world.answers?.length) Object.assign(world.rechecks[followed], world.answers.shift()(world));
    const data = followed ? { recheck: world.rechecks?.[followed] || null } : answer(world, path, url.searchParams);
    return data ? send(200, { data: { measurement_status: "measured", ...data } }) : send(503, { error: "test" });
  });
  await page.goto(`${origin}/governance/rules${query}`, { waitUntil: "commit" });
  await page.waitForSelector("#rx .rx-tabs");
  return page;
}
const text = (page, selector = "#rx") => page.locator(selector).first().innerText();
const has = (page, part) => page.waitForFunction((t) => document.getElementById("rx").innerText.includes(t), part);
const tab = (page, name) => page.locator(`#rx [role=tab][data-tab="${name}"]`);
const row = (page, id) => page.locator(`#rx [data-open="${id}"]`);
const toggle = (page, id) => page.locator(`#rx [data-sw="${id}"]`).first();
async function until(check) {
  for (let i = 0; i < 60; i += 1) { if (await check()) return; await new Promise((r) => setTimeout(r, 50)); }
  assert.fail(String(check));
}

const SCENARIOS = {
  async "it waits with placeholders, then shows what was found and no catalog size"(browser, origin) {
    const page = await open(browser, origin, { held: ["index"] });
    await page.waitForSelector("#rx [aria-busy=true] .rx-skel");
    assert.doesNotMatch(await text(page), /\d|불러오지 못했습니다|없음/, "waiting is not a number and not a failure");
    page.release.index();
    await has(page, "조치할 항목 3개");
    const shown = await text(page);
    assert.match(shown, /핵심 자산 삭제 방지 없음/);
    assert.doesNotMatch(shown, /14,427|1,200/, "the size of a catalog is not shown");
    assert.deepEqual(await page.locator("#rx [role=tab]").allInnerTexts(), ["조치할 항목", "답변할 항목", "탐지 규칙", "필수 관제", "표준 기준", "취약점", "Azure 권장 조치"]);
    assert.deepEqual(page.world.asked.filter((u) => /cves/.test(u)).map((u) => u.match(/offset=\d+/)[0]), ["offset=0", "offset=300"], "every CVE that was found is read");
    assert.deepEqual(page.errors, []);
  },
  async "the most serious problem comes first with what to do, and a missing picture becomes the plain one"(browser, origin) {
    const page = await open(browser, origin);
    await has(page, "조치할 항목 3개");
    const names = await page.locator("#rx .td-sec h3").allInnerTexts(), order = ["긴급", "높음", "보통", "낮음"];
    assert.deepEqual(names, order.filter((k) => names.includes(k)));
    assert.match(await page.locator('#rx .td-item[data-open="sub-shield.ap-02"]').innerText(), /Key Vault 2개[^]*삭제 잠금을 걸고 Key Vault의 영구 삭제 방지를 켜세요/);
    await page.locator("#rx [data-sev=critical]").click();
    assert.deepEqual(await page.locator("#rx .td-sec h3").allInnerTexts(), ["긴급"], "a severity leaves only its own problems");
    await page.locator("#rx [data-sev=critical]").click();
    await page.route("**/azure-icons/no-such.svg", (route) => route.fulfill({ status: 404, body: "" }));
    await page.evaluate(() => { document.querySelector("#rx img.rx-az").src = "/azure-icons/no-such.svg"; });
    await until(async () => (await page.locator("#rx img.rx-az").first().getAttribute("src")) === "/azure-icons/resource-graph.svg");
    assert.deepEqual(page.errors, []);
  },
  async "a question with a date stands first and says how late it is"(browser, origin) {
    const old = (id, days) => ({ id, title_ko: `${id} 종료`, title_en: `${id} ends`, retirement_date: "2026-12-15", retirement_days_left: days, active_count: 8, resource_types: ["secret-store"] });
    const ask = (id, more) => ({ request_id: `mcsb:${id}`, control_id: id, domain_kind: "framework", framework: "mcsb", title_ko: `${id} 확인`, title_en: `${id} check`, reason_unobservable_ko: "조직·절차 통제입니다.", ...more });
    const world = estate();
    Object.assign(world, { advice: [old("adv.later", 200), { ...old("adv.over", -15), retirement_date: "2026-12-01" }, { ...old("adv.near", 1), retirement_date: "2026-12-10" }], questions: [ask("IR-1"), ask("AM-2", { reason_unobservable_ko: "자료가 아직 없습니다." })] });
    const page = await open(browser, origin, { query: "?tab=ask", world });
    await has(page, "답변할 항목 4개");
    assert.deepEqual(await page.locator("#rx .td-date b").allInnerTexts(), ["15일 지남", "1일 남음", "200일 남음"]);
    assert.deepEqual(await page.locator("#rx .is-date").evaluateAll((l) => l.map((x) => (x.classList.contains("is-over") ? "over" : x.classList.contains("is-near") ? "near" : ""))), ["over", "near", ""]);
    assert.match(await page.locator("#rx .is-date").first().innerText(), /리소스 8개를 확인하고 사용 여부를 답하세요/);
    assert.doesNotMatch(await text(page), /AM-2/, "what waits for data stays folded");
    await page.locator("#rx [data-wait]").click();
    await has(page, "AM-2 확인");
    await page.locator("#rx [data-wait]").click();
    await until(async () => !/AM-2/.test(await text(page)));
    await page.locator("#rx .is-date").first().click();
    await has(page, "쓰지 않음");
    assert.deepEqual(page.errors, []);
  },
  async "a failure says so and can be tried again"(browser, origin) {
    const world = estate();
    world.broken.add("index");
    const page = await open(browser, origin, { world });
    await has(page, "자료를 불러오지 못했습니다.");
    assert.doesNotMatch(await text(page), /조치할 항목 없음/, "a failure is not good news");
    world.broken.clear();
    await page.locator('#rx [data-job="reload"]').click();
    await has(page, "조치할 항목 3개");
    const partly = estate();
    partly.broken.add("cves");
    const second = await open(browser, origin, { world: partly });
    await has(second, "자료를 불러오지 못했습니다.");
    await tab(second, "rules").click();
    await has(second, "핵심 자산 삭제 방지");
  },
  async "the running services say what was not checked, and a failed answer is asked for once"(browser, origin) {
    const failed = await open(browser, origin, { query: "?tab=vuln" });
    await has(failed, "실행 중인 서비스의 확인 상태를 읽지 못함");
    await failed.waitForTimeout(500);
    const asked = () => failed.world.asked.filter((u) => u.includes("security/services")).length;
    assert.equal(asked(), 1, "drawing the screen does not ask again");
    const at = (name, more) => ({ id: `scope-1/resource-group/rg-1/providers/microsoft.compute/virtualmachines/${name}`, name, type: "compute.vm", cluster: null, namespace: "", group: "rg-1", subscription: "Sub one", of_platform: false, off: false, approval: null, packages: 0, vulnerabilities: 0, reasons: [], parts: [], state: "checked", ...more });
    failed.world.services = { unread_clusters: [], lists: { status: "fresh", stale: false, age_days: 0 }, services: [at("vm-dark", { state: "unchecked", reasons: ["needs_approval"], approval: "k1" }), at("vm-old", { packages: 9, vulnerabilities: 448 }), at("vm-calm", { packages: 9 })] };
    Object.assign(failed.world.places.places[1], { whole: 448 });
    await failed.goto(`${origin}/governance/rules?tab=vuln`);
    await has(failed, "확인 못 한 서비스 1개");
    assert.match((await failed.locator("#rx .vx-place header").allInnerTexts())[1], /개만 표시, 전체 보기[\s\S]*448/, "a list that was cut says so");
    await failed.locator('#rx [data-vv="services"]').first().click();
    await has(failed, "vm-dark");
    const shown = await text(failed);
    assert.match(shown, /vm-old[\s\S]*448/);
    assert.doesNotMatch(shown, /vm-dark[^\n]*\n?[^\n]*취약점 없음/, "what was not checked never looks safe");
    assert.deepEqual(failed.errors, []);
  },
  async "one click switches a mandatory rule, and the log names the person"(browser, origin) {
    const page = await open(browser, origin, { query: "?tab=rules&item=sub-shield.ap-02" });
    const button = toggle(page, "sub-shield.ap-02");
    assert.equal(await button.getAttribute("aria-checked"), "true");
    await button.click();
    assert.equal(await button.getAttribute("aria-checked"), "false", "it changes at once");
    await until(() => page.world.writes.length === 1);
    assert.deepEqual(page.world.writes[0], { method: "PATCH", path: "/api/v1/governance/rules/sub-shield.ap-02/activation", body: { enabled: false } });
    assert.equal(await page.locator("dialog[open], [role=alertdialog]:visible").count(), 0, "nothing asks for a confirmation");
    await page.locator('#rx [data-close]').click();
    await page.locator('#rx [data-log="1"]').click();
    await has(page, "operator@example.com");
    assert.match(await text(page, "#rx .rx-logs"), /핵심 자산 삭제 방지/);
    await tab(page, "todo").click();
    await has(page, "조치할 항목 2개");
    assert.match(await text(page), /규칙을 꺼서 보이지 않는 항목 1개/, "a rule that is off never hides its item in silence");
    assert.deepEqual(page.errors, []);
  },
  async "quick clicks are saved in order, and a refused change goes back"(browser, origin) {
    const page = await open(browser, origin, { query: "?tab=rules&item=secret-store.fine" });
    const button = toggle(page, "secret-store.fine");
    await button.click(); await button.click(); await button.click();
    await until(() => page.world.writes.length === 3);
    assert.deepEqual(page.world.writes.map((w) => w.body.enabled), [false, true, false]);
    page.world.refuse = { status: 403, code: "forbidden" };
    await button.click();
    await until(() => page.world.writes.length === 4);
    await until(async () => (await button.getAttribute("aria-checked")) === "false");
    await page.getByText("이 계정에는 바꿀 권한이 없습니다.").first().waitFor();
  },
  async "an exemption is asked for one resource and takes it out of the item"(browser, origin) {
    const page = await open(browser, origin, { query: "?tab=todo&item=sub-shield.ap-02" });
    await has(page, "kv-1");
    await page.locator('#rx [data-form="exempt"]').click();
    const form = page.locator('#rx form[data-send="exempt"]');
    await form.locator('[name="target"]').selectOption(vault(1).id);
    await form.locator('[name="note"]').fill("점검 기간 동안 그대로 둡니다");
    await form.locator('[type="submit"]').click();
    await until(() => page.world.exemptions.length === 1);
    const [saved] = page.world.exemptions;
    assert.deepEqual([saved.rule_id, saved.subscription_id, saved.target_node_id, saved.rationale], ["sub-shield.ap-02", "scope-1", vault(1).id, "점검 기간 동안 그대로 둡니다"]);
    await until(async () => /1개/.test(await row(page, "sub-shield.ap-02").innerText()));
  },
  async "checking again waits for the answer and then shows the new result"(browser, origin) {
    for (const [locale, waits, still, unread, gone] of [
      ["ko-KR", "Azure에서 다시 읽고 있습니다", "아직 1곳에 문제가 있습니다", "Azure를 새로 읽지 못해", "문제가 없습니다"],
      ["en-US", "Reading from Azure again", "still there in 1 place.", "Azure could not be read", "There is no problem"],
    ]) {
      const world = estate(), answered_at = new Date().toISOString(), id = "secret-store.evil";
      const page = await open(browser, origin, { query: `?tab=todo&item=${id}&lang=${locale.slice(0, 2)}`, world, locale });
      const check = page.locator('#rx [data-job="verify"]');
      world.answers = [() => ({}), () => ({ state: "checked", answered_at, violated: 1, compliant: 3, undecided: 0, settings_not_read: 0 })];
      await check.click();
      await has(page, waits);
      await has(page, still);
      // Without a new read there is no result, and the problem stays in the list.
      world.answers = [() => ({ state: "not_checked", reason: "azure_not_read", answered_at })];
      await check.click();
      await has(page, unread);
      assert.equal(await row(page, id).count() > 0, true);
      world.answers = [(w) => {
        Object.assign(w.rules.find((r) => r.id === id), { violated: 0 });
        delete w.hits[id];
        return { state: "checked", answered_at, violated: 0, compliant: 4 };
      }];
      await check.click();
      await page.waitForFunction((t) => document.body.innerText.includes(t), gone);
      await until(async () => (await row(page, id).count()) === 0);
      assert.deepEqual(page.errors, []);
      // Somebody who opens the page during the check sees that it runs.
      const other = estate();
      other.rechecks = { [id]: { state: "waiting", requested_at: answered_at } };
      await has(await open(browser, origin, { query: `?tab=todo&item=${id}&lang=${locale.slice(0, 2)}`, world: other, locale }), waits);
    }
  },
  async "every rule can be looked up, and only rules with a check have a switch"(browser, origin) {
    const page = await open(browser, origin, { query: "?tab=rules" });
    await has(page, "/ 1,204");
    assert.equal(await page.locator("#rx .rx-line:not(.is-head)").count(), 50);
    assert.equal(await page.locator("#rx [role=switch]").count(), 4);
    await page.locator('#rx [data-page="2"]').first().click();
    await has(page, "51-100 / 1,204");
    await page.locator("#rx .rx-search").fill("number 1199");
    await until(async () => (await page.locator("#rx .rx-line:not(.is-head)").count()) === 1);
    assert.equal(await page.evaluate(() => document.activeElement.value), "number 1199", "typing goes on while the list changes");
  },
  async "old links open the same place, and a copied address comes back"(browser, origin) {
    const world = estate();
    for (const [query, name, part] of [
      ["?framework=mandatory-monitoring&control=fdai.mon.al-24", "watch", "백업을 끄면 알립니다."],
      ["?view=mandatory&control=fdai.mon.al-24", "watch", "백업을 끄면 알립니다."],
      ["?framework=mcsb", "std", "C-1 통제"], ["?framework=rules-all", "rules", "탐지 규칙"], ["?framework=sec-cves", "vuln", "CVE"], ["?view=security&search=NVIDIA", "vuln", "CVE"],
      ["?framework=adv-waf", "adv", "Azure 권장 조치"], ["?item=secret-store.fine", "rules", "secret-store.fine"], ["?tab=rules&view=log", "rules", "변경 기록"],
    ]) {
      const page = await open(browser, origin, { query, world });
      assert.equal(await tab(page, name).getAttribute("aria-selected"), "true", query);
      await has(page, part);
      await page.context().close();
    }
    const page = await open(browser, origin, { query: "?tab=todo&item=sub-shield.ap-02" });
    await page.waitForSelector("#rx .rx-panel h3");
    await page.keyboard.press("Escape");
    await until(async () => !(await page.locator("#rx .rx-panel").count()));
    assert.equal(new URL(page.url()).search, "");
    await tab(page, "std").click();
    await until(() => new URL(page.url()).searchParams.get("tab") === "std");
    await page.goBack().catch(() => {});
    assert.deepEqual(page.errors, []);
  },
  async "the alerts of deleted targets are apart and leave with one click"(browser, origin) {
    const page = await open(browser, origin, { query: "?tab=watch" });
    await has(page, "확인할 알림 3건");
    await row(page, MITRE.id).first().click();
    await has(page, "대상이 삭제됨");
    assert.match(await text(page, "#rx .rx-panel .sh-alerts ol"), /rsv-1/);
    assert.doesNotMatch(await text(page, "#rx .rx-panel .sh-alerts ol"), /rsv-[23]/);
    await page.locator("#rx .sh-gone .sh-ack").click();
    await has(page, "확인할 알림 1건");
    assert.equal(page.world.writes.length, 1, "one request for both");
    assert.equal(await page.locator("#rx .sh-gone").count(), 0);
    assert.deepEqual(page.errors, []);
  },
  async "the vulnerability tab says when the lists were updated and updates them"(browser, origin) {
    const page = await open(browser, origin, { query: "?tab=vuln" });
    await has(page, "CVE 목록 갱신 2시간 전 · 6시간마다 자동 갱신");
    await page.locator('#rx [data-job="sync"]').click();
    await has(page, "갱신했습니다.");
    assert.deepEqual(page.world.writes.map((w) => w.path), ["/api/v1/governance/security/cves/sync"]);
  },
  async "the vulnerability map names each place, its change, and the resources"(browser, origin) {
    const page = await open(browser, origin, { query: "?tab=vuln" });
    await has(page, "3곳에 취약점 20개");
    await has(page, "실제 공격에 쓰인 취약점 1개 · 인터넷에 열린 곳 1곳");
    assert.deepEqual(await page.locator("#rx .vx-place h3").allTextContents(), ["가상 머신 2개", "reg/base:1", "shop"]);
    assert.match(await text(page, "#rx .vx-place.is-old"), /다시 검사 필요/);
    await page.locator("#rx .vx-tile", { hasText: "vm-1" }).click();
    assert.match(await text(page, "#rx .rx-panel"), /운영 체제와 프로그램 업데이트하기[\s\S]*vm-1[\s\S]*인터넷에 열린 리소스 1개[\s\S]*vm-2/);
    // The address opens the same change again.
    const again = await open(browser, origin, { query: new URL(page.url()).search });
    await has(again, "운영 체제와 프로그램 업데이트하기");
    // A filter leaves only what fits, and a tile then says how many of its vulnerabilities do.
    await page.locator('#rx [data-fset="v=critical"]').click();
    assert.deepEqual(await page.locator("#rx .vx-tile:not(.is-dim)").allTextContents(), ["vm-11"]);
    assert.equal(await page.locator("#rx .vx-place").count(), 1);
    assert.deepEqual(page.errors, []);
    assert.equal(await page.evaluate(() => window.__xss), undefined);
  },
  async "an image can be checked again, a repository without a folder says why not"(browser, origin) {
    const page = await open(browser, origin, { query: "?tab=vuln&item=image:reg/base:1:package:pip" });
    await has(page, 'pip install --upgrade "pip>=26.2.0"');
    page.world.places.places[1].fixes.pop();
    await page.locator("#rx [data-rescan]").click();
    await page.waitForFunction(() => !document.querySelector("#rx .rx-panel"));
    assert.deepEqual(page.world.writes.map((w) => [w.path, w.body]), [["/api/v1/operations/code-security/scan-image", { image_target: "reg/base:1", repo_id: "images" }]]);
    await page.locator("#rx .vx-place.is-old .vx-tile").click();
    await has(page, "폴더가 등록되지 않아");
    assert.equal(await page.locator("#rx [data-rescan]").count(), 0);
    assert.equal(await page.locator("#rx [data-cmd]").count(), 0, "a strange name never becomes a command to copy");
  },
  async "a running image, one that nothing runs, and an unknown one are told apart"(browser, origin) {
    const inCluster = "/subscriptions/s-1/resourceGroups/rg-1/providers/Microsoft.ContainerService/managedClusters/aks-1/kubernetes/deployment/web";
    const runs = [{ id: "scope-1/resource-group/rg-2/providers/microsoft.app/containerapps/quiet", name: "quiet", type: "container-app", namespace: "", internet: false }, { id: inCluster, name: "web", type: "kubernetes-workload", namespace: "shop", internet: true }];
    const show = async (image, more) => {
      const world = estate(), all = world.places.places;
      Object.assign(world.places, more);
      Object.assign(all[1], image);
      Object.assign(all[1].fixes[1], image.fix);
      const page = await open(browser, origin, { query: "?tab=vuln&item=image:reg/base:1:package:pip", world });
      await page.locator("#rx .rx-panel h4", { hasText: /실행 중인 리소스|시작할 때만/ }).first().waitFor();
      assert.deepEqual(page.errors, []);
      return [await text(page, "#rx .rx-panel"), (await page.locator("#rx .vx-place header p").allTextContents())[1], page];
    };
    const [live, liveHead, page] = await show({ running_on: runs, internet: true, recheck: "scheduled", next_check_at: new Date(Date.now() + 86400000).toISOString() });
    assert.match(live, /실행 중인 리소스 2개[\s\S]*web[\s\S]*인터넷에 열림[\s\S]*aks-1 \/ shop[\s\S]*quiet[\s\S]*rg-2/, "what is open to the internet comes first");
    assert.match(live, /마지막 검사[^\n]*다음 /);
    assert.match(liveHead, /web 외 1개에서 실행 중[\s\S]*인터넷에 열린 리소스 1개/);
    await page.locator("#rx .rx-filter summary").click();
    await page.locator('#rx [data-fset="live=1"]').click();
    assert.deepEqual(await page.locator("#rx .vx-place h3").allTextContents(), ["가상 머신 2개", "reg/base:1"]);
    const starter = { id: `${inCluster}-2`, name: "worker", type: "kubernetes.deployment", namespace: "shop", internet: false, start_only: true };
    const [both, bothHead, bothPage] = await show({ running_on: [starter, runs[0]] });
    assert.match(both, /실행 중인 리소스 1개[\s\S]*quiet[\s\S]*시작할 때만 실행하는 리소스 1개[\s\S]*worker[\s\S]*다음에 시작할 때 다시 실행됩니다/);
    assert.match(bothHead, /quiet에서 실행 중/);
    assert.equal((both.match(/시작할 때만/g) || []).length, 1);
    await bothPage.close();
    const [start, startHead, startPage] = await show({ running_on: [starter] });
    assert.match(startHead, /시작할 때만 실행 \(worker\)/);
    assert.doesNotMatch(start, /실행 중인 리소스 \d|없음\. FDAI/);
    await startPage.locator("#rx .rx-filter summary").click();
    await startPage.locator('#rx [data-fset="live=1"]').click();
    assert.deepEqual(await startPage.locator("#rx .vx-place h3").allTextContents(), ["가상 머신 2개"], "what runs only at the start is not running now");
    const [idle, idleHead] = await show({ fix: { to: "", fix_state: "none_published" } }, { running_images: { read: true, unread_clusters: [] } });
    assert.match(idle, /없음\. FDAI가 읽은 리소스 가운데/);
    assert.match(idle, /아직 없음[\s\S]*고쳐진 버전이 아직 나오지 않았습니다[\s\S]*정기 검사가 꺼져 있음/);
    assert.doesNotMatch(idle, /pip install/, "no command for a fix that does not exist");
    assert.match(idleHead, /실행하는 리소스 없음/);
    const [dark, darkHead, darkPage] = await show({}, { running_images: { read: true, unread_clusters: ["aks-dark"] }, unconfirmed: 2, unconfirmed_cves: [{ cve: "CVE-2026-1", severity: null, resources: [], resource_count: null, reason: "resource_not_recorded" }, { cve: "CVE-2026-2", severity: "high", resources: [{ id: "/subscriptions/s-1/resourceGroups/rg-old/providers/Microsoft.Compute/virtualMachines/vm-gone", name: "vm-gone" }], resource_count: 1, reason: "resource_not_in_inventory" }] });
    assert.match(dark, /모름\. FDAI가 읽은 리소스에는 없지만, aks-dark/);
    assert.match(darkHead, /실행 여부 모름/);
    await darkPage.locator('#rx [data-open="vx:dark"]').click();
    await has(darkPage, "이 클러스터에서 어떤 이미지가 실행되는지 모릅니다.");
    await darkPage.locator('#rx [data-open="vx:unsure"]').click();
    await has(darkPage, "Defender가 알려 준 리소스");
    assert.match(await text(darkPage, "#rx .rx-panel"), /vm-gone[\s\S]*rg-old[\s\S]*CVE-2026-2[\s\S]*높음, vm-gone[\s\S]*리소스 기록이 없는 취약점[\s\S]*CVE-2026-1[\s\S]*심각도 모름/);
    const [unread] = await show({ running_known: false, running_on: null });
    assert.match(unread, /모름\. 리소스 목록을 불러오지 못했습니다\./);
  },
  async "an image that was not fully checked never looks safe, and is checked again when its list has arrived"(browser, origin) {
    const gap = (image, reason, kinds, now) => ({ image, image_target: `registry://${image}`, repo: "images", observed_at: new Date(Date.now() - 3600000).toISOString(), gaps: [{ reason, kinds, available_now: now }] });
    const gaps = () => [gap("reg/base:1", "list_missing", ["ubuntu"], true), gap("reg/two:1", "no_list", [], true), gap("reg/three:1", "list_missing", ["wolfi"], false), gap(`reg/${EVIL}`, "release_missing", ["alpine 99"], false)];
    const world = estate();
    world.places.unchecked_images = gaps();
    const page = await open(browser, origin, { query: "?tab=vuln", world });
    await has(page, "다 검사하지 못한 이미지 4개");
    assert.deepEqual((await page.locator("#rx .vx-place header p").allTextContents()).map((x) => x.includes("일부 패키지 확인 못 함")), [false, true, false]);
    await page.locator("#rx .vx-place").nth(1).locator(".vx-tile").first().click();
    assert.match(await text(page, "#rx .rx-panel"), /여기 없는 취약점이 더 있을 수 있습니다\.[\s\S]*Ubuntu 목록이 없었습니다\. 지금은 있습니다\./);
    await page.locator('#rx [data-open="vx:gap"]').first().click();
    await has(page, "2개 모두 다시 검사");
    assert.match(await text(page, "#rx .rx-panel"), /다시 검사할 이미지 2개[\s\S]*reg\/base:1[\s\S]*reg\/two:1[\s\S]*목록이 필요한 이미지 1개[\s\S]*Wolfi 패키지는 취약점 목록이 없어[\s\S]*FDAI로 확인할 수 없는 이미지 1개[\s\S]*Alpine 99 버전은/);
    world.places.unchecked_images = gaps().slice(2);
    await page.locator("#rx [data-regap]").click();
    await has(page, "이미지 2개를 검사했습니다.");
    assert.deepEqual(world.writes.map((w) => w.body.image_target), ["reg/base:1", "reg/two:1"]);
    assert.equal(await page.locator("#rx [data-regap]").count(), 0, "what a new check cannot close offers none");
    const none = await open(browser, origin, { query: "?tab=vuln", world: { ...estate(), places: { ...PLACES(), places: [], total: 0, cves: {}, unconfirmed: null, unchecked_images: gaps() } } });
    await has(none, "안전하다고 볼 수 없습니다.");
    assert.doesNotMatch(await text(none, "#rx"), /검사한 곳에서 취약점이 나오지 않았습니다/);
    assert.deepEqual([...page.errors, ...none.errors], []);
    assert.equal(await page.evaluate(() => window.__xss), undefined);
  },
  async "no check and no finding are told apart"(browser, origin) {
    const none = { ...PLACES(), places: [], total: 0, cves: {}, unconfirmed: null };
    const never = await open(browser, origin, { query: "?tab=vuln", world: { ...estate(), places: { ...none, checked: false, azure_read: false } } });
    await has(never, "아직 취약점을 검사하지 않았습니다.");
    await has(never, "Azure 리소스의 취약점은 지금 읽지 못했습니다.");
    const clean = await open(browser, origin, { query: "?tab=vuln", world: { ...estate(), places: none } });
    await has(clean, "검사한 곳에서 취약점이 나오지 않았습니다.");
    const world = estate();
    world.broken.add("places");
    const failed = await open(browser, origin, { query: "?tab=vuln", world });
    await has(failed, "자료를 불러오지 못했습니다.");
  },
  async "an answer that names a gap does not count as met"(browser, origin) {
    const page = await open(browser, origin, { query: "?framework=mcsb&item=C-3" });
    await page.locator('#rx .rx-panel h3', { hasText: "C-3" }).waitFor();
    assert.match(await text(page, "#rx .rx-panel"), /개선 필요[\s\S]*아직 다 맞추지 못했다고 답했습니다\./);
  },
  async "a name from Azure cannot run as code"(browser, origin) {
    const page = await open(browser, origin, { query: "?tab=todo&item=secret-store.evil" });
    await has(page, "kv-3");
    assert.ok((await text(page)).includes("onerror"), "the name is shown as text");
    // Even markup that reached the page without an escape would lose what can run.
    assert.equal(await page.evaluate(() => window.__xss), undefined);
    assert.equal(await page.locator("#rx [onerror], #rx script").count(), 0);
  },
  async "the English screen holds no Korean, and a narrow window needs no sideways scrolling"(browser, origin) {
    const world = estate();
    for (const [query, wait] of [["", "3 items to fix"], ["?tab=rules", "Detection rules"], ["?tab=watch&item=fdai.mon.al-24", "Inhibit System Recovery"], ["?tab=std", "MCSB"], ["?tab=vuln", "Vulnerabilities"], ["?tab=ask", "answer"]]) {
      const page = await open(browser, origin, { query, world, locale: "en-US", viewport: { width: 390, height: 844 } });
      await page.waitForFunction((t) => document.getElementById("rx").textContent.includes(t), wait);
      const all = await page.evaluate(() => document.getElementById("rx").textContent);
      assert.doesNotMatch(all, HANGUL, `${query}: ${all.match(/.{0,30}[가-힣].{0,30}/)?.[0]}`);
      assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1), `${query} is wider than the window`);
      await page.context().close();
    }
  },
};

(async () => {
  const playwright = loadPlaywright();
  if (!playwright) {
    console.error("needs-infrastructure: Playwright is not installed");
    process.exit(2);
  }
  const server = await startServer({ runtimeAssets: true });
  const origin = `http://127.0.0.1:${server.address().port}`;
  let browser;
  try {
    browser = await playwright.chromium.launch({ headless: true });
  } catch (error) {
    console.error(`needs-infrastructure: ${error.message.split("\n")[0]}`);
    process.exit(2);
  }
  const results = await fewAtOnce(Object.entries(SCENARIOS), async ([name, run]) => {
    try {
      await run(browser, origin);
      console.log(`ok - ${name}`);
      return true;
    } catch (error) {
      console.error(`not ok - ${name}\n${error.stack}`);
      return false;
    }
  });
  await browser.close();
  server.close();
  process.exit(results.every(Boolean) ? 0 : 1);
})();
