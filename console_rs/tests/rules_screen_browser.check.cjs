// Real-browser check of the operating rules screen: shipped shell, CSS and scripts against a small
// estate that answers from here. Every change is caught and never leaves this process.
//
// Run: node console_rs/tests/rules_screen_browser.check.cjs
// Exit codes: 0 = passed, 1 = failed, 2 = Playwright or its browser is missing.
const assert = require("node:assert/strict");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");

const HANGUL = /[가-힣]/;
const EVIL = '<img src=x onerror="window.__xss=1">';
const vault = (n) => ({ id: `scope-1/resource-group/rg-1/providers/microsoft.keyvault/vaults/kv-${n}`, name: `kv-${n}`, type: "secret-store", group: "rg-1" });
const rule = (id, more) => ({ id, title_ko: `${id} 규칙`, title_en: `${id} rule`, type: "secret-store", source: "fdai", severity: "medium", detect_only: true, exemption_allowed: true, on: true, judged: true, violated: 0, checked: 3, at_ms: Date.now() - 60000, ...more });
const cve = (n) => ({ cve_id: `CVE-2026-${1000 + n}`, title: `CVE ${n}`, title_en: `CVE ${n}`, severity: n ? "medium" : "critical", priority_tier: n ? "P2" : "P0", primary_product_name: `shop · library-${n % 5}@1`, runtime_detected: true });
const CVES = Array.from({ length: 350 }, (_, n) => cve(n));
const REFERENCE = Array.from({ length: 1200 }, (_, n) => [`azure-builtin.${n}`, `Reference rule number ${n}`, "", "microsoft.keyvault.vaults", "azure_policy", "medium"]);
const control = (id, assessment_state, more) => ({ id, control_id: id, framework: "mcsb", title_ko: `${id} 통제`, title_en: `Control ${id}`, assessment_state, choices: [], rule_ids: [], ...more });
const CONTROLS = [control("C-1", "auto_violated"), control("C-2", "auto_compliant"), control("C-3", "operator_interviewed", { satisfaction: "violated", interview: { selected_choices: ["planned_remediation"] } }), control("C-4", "interview_required")];
const MITRE = { id: "fdai.mon.al-24", section: "activity_log", tier: "core", title_en: "Backup protection removed", title_ko: "백업 보호 해제", priority: "high", azure_operations: ["Microsoft.RecoveryServices/vaults/delete"], data_sources: ["AzureActivity"], criteria_ko: "백업을 끄면 알립니다.", criteria_en: "It alerts when a backup is turned off.", rollout_mode: "shadow", mitre_techniques: ["T1490"], existing_det_refs: ["DET-075"], detections: [] };

/** A fresh estate for each page, so that no scenario sees the changes of another one. */
function estate() {
  const rules = [
    rule("sub-shield.ap-02", { source: "subscription-shield", severity: "critical", violated: 2, title_ko: "핵심 자산 삭제 방지", title_en: "Critical assets need delete protection" }),
    rule("secret-store.evil", { severity: "high", violated: 1, title_ko: EVIL, title_en: EVIL }),
    rule("secret-store.fine"), rule("secret-store.waiting", { judged: false }),
  ];
  return { rules, hits: { "sub-shield.ap-02": [vault(1), vault(2)], "secret-store.evil": [vault(3)] }, changes: [], exemptions: [], writes: [], asked: [], refuse: null, held: {}, broken: new Set() };
}
function answer(world, path, q) {
  const page = (list) => list.slice(Number(q.get("offset") || 0), Number(q.get("offset") || 0) + Number(q.get("limit") || 50));
  const GOV = "/api/v1/governance/";
  switch (path) {
    case `${GOV}rules/index`: return { scope: null, checked_at_ms: Date.now() - 60000, named_per_rule: 200, rules: world.rules, hits: world.hits, findings: [] };
    case `${GOV}rules/reference`: return { columns: [], rows: REFERENCE };
    case `${GOV}rules/changes`: return { changes: world.changes, has_more: false, cursor: null };
    case `${GOV}exemptions`: return { exemptions: world.exemptions };
    case `${GOV}security/cves`: {
      if (Number(q.get("limit")) > 300) return null;
      const list = q.get("runtime_only") ? CVES : CVES.concat(cve(9000));
      return { cves: page(list), summary: { filtered_total: list.length, msrc_total_cves: 14427 } };
    }
    case `${GOV}frameworks/summary`: return { frameworks: [{ key: "mcsb", title_ko: "MCSB", title_en: "MCSB", total: 4, auto_violated: 1, auto_compliant: 1, operator_interviewed: 1, interview_satisfied: 0, interview_not_applicable: 0, interview_required: 1, awaiting_evidence: 0, not_in_scope: 0 }] };
    case `${GOV}frameworks`: return { controls: page(CONTROLS), counts: { mcsb: 4 }, total: 4, filtered_total: 4 };
    case `${GOV}mandatory-controls`: return { controls: [MITRE] };
    case `${GOV}interviews/queue`: return { open_count: 0, items: [] };
    case "/api/v1/advisor/recommendations": return { items: [] };
    default: return null;
  }
}

async function open(browser, origin, { query = "", world = estate(), locale = "ko-KR", viewport = { width: 1440, height: 900 }, held = [] } = {}) {
  const context = await browser.newContext({ viewport, locale });
  const page = await context.newPage();
  page.setDefaultTimeout(10000);
  Object.assign(page, { errors: [], world, release: {} });
  page.on("pageerror", (e) => page.errors.push(e.message));
  page.on("dialog", (d) => { page.errors.push(`dialog: ${d.message()}`); d.dismiss(); });
  const gates = Object.fromEntries(held.map((path) => [path, new Promise((resolve) => { page.release[path] = resolve; })]));
  await page.route((u) => /^\/api\/v1\/(governance|advisor)\//.test(u.pathname), async (route) => {
    const request = route.request(), url = new URL(request.url()), path = decodeURIComponent(url.pathname);
    const send = (status, json) => route.fulfill({ status, json }).catch(() => {});
    if (request.method() !== "GET") {
      const body = request.postDataJSON(), name = path.match(/rules\/(.+)\/activation$/)?.[1];
      world.writes.push({ method: request.method(), path, body });
      if (world.refuse) return send(world.refuse.status, { error: { code: world.refuse.code } });
      if (name) { world.rules.find((r) => r.id === name).on = body.enabled; world.changes.unshift({ at_ms: Date.now(), rule_id: name, before: !body.enabled, after: body.enabled, actor_id: "id-1", actor_name: "operator@example.com" }); }
      if (path.endsWith("/exemptions")) world.exemptions.push({ ...body, status: "active" });
      return send(200, { data: { persisted: true } });
    }
    world.asked.push(url.pathname + url.search);
    const end = path.split("/").pop();
    if (gates[end]) await gates[end];
    if (world.broken.has(end)) return send(503, { error: "test" });
    const data = answer(world, path, url.searchParams);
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
    assert.doesNotMatch(shown, /14,427|1,200|350/);
    assert.deepEqual(await page.locator("#rx [role=tab]").allInnerTexts(), ["조치할 항목", "답변할 항목", "탐지 규칙", "필수 관제", "표준 기준", "취약점", "Azure 권장 조치"]);
    assert.deepEqual(page.world.asked.filter((u) => /cves/.test(u)).map((u) => u.match(/offset=\d+/)[0]), ["offset=0", "offset=300"], "every CVE that was found is read");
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
  const results = await Promise.all(Object.entries(SCENARIOS).map(async ([name, run]) => {
    try {
      await run(browser, origin);
      console.log(`ok - ${name}`);
      return true;
    } catch (error) {
      console.error(`not ok - ${name}\n${error.stack}`);
      return false;
    }
  }));
  await browser.close();
  server.close();
  process.exit(results.every(Boolean) ? 0 : 1);
})();
