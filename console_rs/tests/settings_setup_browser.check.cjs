// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check for deployment, monitoring scope, environment and diagnostics in the settings:
// detail panels, filters, failed and very large answers. All answers are invented and nothing is saved.
// Run: node console_rs/tests/settings_setup_browser.check.cjs [name part]
// Exit codes: 0 = pass, 1 = failure, 2 = needs infrastructure.
const assert = require("node:assert/strict");
const { fewAtOnce, loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");
const { invented } = require("./lite_drawers_browser.check.cjs");
const { HEALTH, FILE } = require("./self_health.fixture.cjs");

const guid = (n) => `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`;
const base = invented();
const DRAWER = "#fdaiPartsDrawer";

// `answers` maps a path to a body, or to a function of the invented body; a number is a failing status.
async function open(browser, origin, url, answers = {}, options = {}) {
  const context = await browser.newContext({ viewport: { width: 1440, height: 1000 }, locale: "ko-KR", serviceWorkers: "block", acceptDownloads: true, ...options });
  const page = await context.newPage();
  page.errors = [];
  page.changes = [];
  page.on("pageerror", (e) => page.errors.push(e.message));
  await context.route("**/api/**", async (route) => {
    const request = route.request();
    const { pathname } = new URL(request.url());
    if (request.method() !== "GET") {
      page.changes.push(`${request.method()} ${pathname}`);
      return route.abort();
    }
    if (/\/stream|\/pulse$/.test(pathname)) return route.fulfill({ contentType: "text/event-stream", body: ": ready\n\n" });
    const answer = await base(request.url());
    const own = answers[pathname];
    if (typeof own === "number") return route.fulfill({ status: own, contentType: "application/json", body: "{}" });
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
const closeDrawer = async (page) => {
  await page.keyboard.press("Escape");
  await page.waitForFunction(() => !window.FdaiParts.drawer.isOpen());
};
const figure = (page, box, n) => page.locator(`${box} .fp-figure`).nth(n).innerText();

const PATHS = "/api/v1/settings/outbound-paths";
const LOG = "/api/v1/settings/service-log";
const HEALTH_API = "/api/v1/settings/health";
const FILE_API = "/api/v1/settings/diagnostic-file";
const outsidePath = (id, state, cause) => ({
  id, state, cause, host: `${id}.example.com`, port: 443, service: "console-web", private_address: false, remote_problem: null,
  name: { ko: `이름 ${id}`, en: `Name ${id}` }, effect: { ko: `영향 ${id}`, en: `Effect ${id}` },
  failing_since: cause ? 1766966400 : null, checked_at: 1766970000, last_reached_at: null,
});

const SCENARIOS = {
  async "the chat is told which item is open and in what state, also from the page button beside a pinned detail"(browser, origin) {
    const page = await open(browser, origin, "/settings/environment");
    const row = page.locator("#slCollectorList [data-collector-row]").first();
    await row.waitFor();
    await page.waitForFunction(() => window.FdaiParts && window.fdaiSetupPanels);
    await page.evaluate(() => {
      window.asked = [];
      window.fdaiAskChatWithContext = (prompt, about) => { window.asked.push({ prompt, ...about }); };
      window.fdaiOpenChatWithPrompt = (prompt, o) => { window.asked.push({ prompt, ...o.focusContext }); };
    });
    await row.click();
    await drawerText(page);
    const shown = await page.evaluate(() => ({ title: document.getElementById("fdaiDrawerTitle").textContent.trim(), id: new URL(location.href).searchParams.get("item") }));
    await page.locator("#fdaiDrawerPin").click();
    // The pinned detail narrows the page, and every entry of the settings menu stays in reach.
    await page.setViewportSize({ width: 1120, height: 900 });
    const cut = await page.waitForFunction(() => {
      const nav = document.getElementById("slUnifiedNav");
      return nav.scrollWidth <= nav.clientWidth + 1 && nav.clientWidth > 500;
    }, null, { timeout: 5000 }).then(() => "", () => "the settings menu is cut off");
    assert.equal(cut, "");
    await page.locator(".sl-sticky-head [data-open-chat-context]").click();
    await page.locator("#fdaiDrawerAskChat").click();
    const [screen, item] = await page.evaluate(() => window.asked);
    assert.ok(screen.prompt.includes(`'${shown.title}'`), screen.prompt);
    assert.equal(item.source_domain, "settings_labs");
    assert.equal(item.source_panel, "settings-environment");
    assert.equal(item.entity_id, shown.id);
    assert.equal(item.entity_kind, shown.id.split(":")[0]);
    assert.equal(item.display_title, shown.title);
    assert.ok(item.raw_reason.length > 10, item.raw_reason);
    assert.deepEqual(page.errors, []);
    await page.context().close();
  },
  async "every deployment step opens its own detail, and the method changes the image step"(browser, origin) {
    const page = await open(browser, origin, "/settings/provision");
    const rows = page.locator("#slProvTabBody [data-prov-row-id]");
    await rows.nth(6).waitFor();
    assert.equal(await rows.count(), 7);
    const seen = new Set();
    for (let i = 0; i < 7; i += 1) {
      const title = (await rows.nth(i).locator("strong").innerText()).replace(/^\d\s*/, "");
      await rows.nth(i).click();
      const text = await drawerText(page);
      assert.ok(text.startsWith(title), `${title} opens ${text.slice(0, 40)}`);
      seen.add(text);
      await closeDrawer(page);
    }
    assert.equal(seen.size, 7);
    const signed = await rows.nth(2).innerText();
    await page.locator('[data-prov-path="hub"]').focus();
    await page.keyboard.press("ArrowRight");
    assert.equal(await page.locator('[data-prov-path="source"]').getAttribute("aria-checked"), "true");
    assert.notEqual(await rows.nth(2).innerText(), signed);
    await page.click('[data-prov-tab="readiness"]');
    assert.ok(await page.locator("#slProvTabBody [data-setup-id^='prov:']").count() > 0);
    // A link to one step opens it again.
    const linked = await open(browser, origin, "/settings/provision?item=stage-4-db-migration");
    assert.match(await drawerText(linked), /시작 점검/);
    assert.deepEqual([...page.errors, ...linked.errors], []);
  },

  async "a failed read says so on every screen and works again on retry"(browser, origin) {
    const cases = [
      ["provision", "/api/v1/operations/provision", "#slProvTabBody", "#slProvTabBody [data-prov-row-id]"],
      ["scope?tab=setup", "/api/v1/operations/onboarding", "#slOnbChecklist", "#slOnbChecklist [data-setup-id]"],
      ["scope", "/api/v1/settings/discovery-readiness", "#slAzReadinessGrid", "#slAzReadinessGrid [data-setup-id]"],
      ["environment", "/api/v1/settings/environment", "#slCollectorList", "#slCollectorList [data-collector-row]"],
      ["diagnostics?view=status", "/api/v1/settings/diagnostics", "#slDiagServiceTbody", "#slDiagServiceTbody [data-diag-service]"],
    ];
    await Promise.all(cases.map(async ([screen, api, box, row]) => {
      const answers = { [api]: 503 };
      const page = await open(browser, origin, `/settings/${screen}`, answers);
      if (box === "#slOnbChecklist") await page.click("#slOnbFold > summary");
      const retry = page.locator(`${box} .fp-state button`);
      await retry.waitFor();
      assert.equal(await page.locator(row).count(), 0, `${api}: no rows after a failure`);
      delete answers[api];
      await retry.click();
      await page.locator(row).first().waitFor();
      assert.equal(await page.locator(`${box} .fp-state button`).count(), 0);
      assert.deepEqual(page.errors, []);
      await page.context().close();
    }));
  },

  async "sixty subscriptions stay readable and each one has a detail"(browser, origin) {
    const ids = Array.from({ length: 60 }, (_, i) => guid(i + 1));
    const page = await open(browser, origin, "/settings/scope", {
      "/api/v1/settings/azure-scope": (b) => ({ ...b, scopes: ids.map((subscriptionId, i) => ({ subscriptionId, mode: i ? "all" : "resourceGroups", resourceGroups: i ? [] : ["rg-app", "rg-data"] })) }),
      // The last one is not visible to the account any more.
      "/api/v1/settings/azure-scope/subscriptions": (b) => ({ ...b, subscriptions: ids.slice(0, 59).map((subscriptionId, i) => ({ ...b.subscriptions[0], subscriptionId, displayName: `example-${i + 1}` })) }),
    });
    await page.waitForFunction(() => /60/.test(document.querySelector("#slScopeFigures .fp-figure")?.innerText || ""));
    await page.click("#slAzScopeDetailsBtn");
    const items = page.locator("#slAzScopeDetails > li");
    await page.waitForFunction(() => /찾을 수 없음/.test(document.querySelector("#slAzScopeDetails > li:last-child")?.innerText || ""));
    assert.equal(await items.count(), 60);
    await items.first().click();
    const first = await drawerText(page);
    assert.ok(/example-1/.test(first) && /리소스 그룹 2개/.test(first) && /rg-app/.test(first), first);
    await closeDrawer(page);
    await items.last().focus();
    await page.keyboard.press("Enter");
    assert.match(await drawerText(page), /보이지 않습니다/);
    await closeDrawer(page);
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    assert.deepEqual(page.errors, []);
  },

  async "a resource group list that arrives late does not take the focus from a subscription"(browser, origin) {
    const page = await open(browser, origin, "/settings/scope", {
      "/api/v1/settings/azure-scope": (b) => ({ ...b, scopes: [1, 2].map((n) => ({ subscriptionId: guid(n), mode: n === 1 ? "resourceGroups" : "all", resourceGroups: n === 1 ? ["rg-app"] : [] })) }),
    });
    let answer;
    const late = new Promise((resolve) => { answer = resolve; });
    await page.route("**/azure-scope/resource-groups*", async (route) => {
      await late;
      return route.fulfill({ contentType: "application/json", body: JSON.stringify({ measurement_status: "measured", resourceGroups: [{ name: "rg-other" }] }) });
    });
    await page.click("#slAzScopeDetailsBtn");
    const items = page.locator("#slAzScopeDetails > li");
    await page.waitForFunction(() => /찾을 수 없음/.test(document.querySelector("#slAzScopeDetails > li:last-child")?.innerText || ""));
    // The first row changes with the answer, the last one stays as it is.
    await items.first().focus();
    answer();
    await page.locator("#slAzScopeDetails [data-az-missing]").waitFor();
    assert.ok(await items.first().evaluate((e) => e === document.activeElement), "the changed row keeps the focus");
    await page.keyboard.press("Enter");
    assert.match(await drawerText(page), /rg-app/);
    await closeDrawer(page);
    assert.deepEqual(page.errors, []);
  },

  async "my own mark on a setup item does not change what was measured"(browser, origin) {
    const page = await open(browser, origin, "/settings/scope?tab=setup", {
      "/api/v1/operations/onboarding": (b) => ({ ...b, data: { ...b.data, onboarding: { ...b.data.onboarding, ready: false, missing_resources: ["example-vault"], missing_role_assignments: [] } } }),
    });
    await page.click("#slOnbFold > summary");
    const open_ = page.locator("#slOnbChecklist .fp-row:has(.tone-sre)");
    await open_.first().waitFor();
    const before = await figure(page, "#slScopeFigures", 2);
    await open_.first().click();
    await drawerText(page);
    await page.getByRole("button", { name: "내가 확인함으로 표시" }).click();
    await page.getByRole("button", { name: "확인 표시 지우기" }).waitFor();
    await closeDrawer(page);
    assert.equal(await figure(page, "#slScopeFigures", 2), before);
    assert.match(await open_.first().innerText(), /내가 확인함/);
    await page.click("#slOnbIncompleteToggleBtn");
    assert.ok(!/내가 확인함/.test(await page.locator("#slOnbChecklist").innerText()));
    assert.deepEqual([page.errors, page.changes], [[], []]);
  },

  async "collectors are searched, filtered, folded and reset, and exports follow the filter"(browser, origin) {
    const collectors = Array.from({ length: 14 }, (_, i) => ({ id: `example-${i}`, status: i > 1 ? "live" : "unmeasured", probe_status: i === 0 ? "failed" : i === 1 ? null : "passed", latency_ms: i, failure_class: i === 1 ? "case_history_unconfigured" : null }));
    const page = await open(browser, origin, "/settings/environment", { "/api/v1/settings/environment": (b) => ({ ...b, data: { ...b.data, collectors } }) });
    const rows = page.locator("#slCollectorList [data-collector-row]");
    await rows.first().waitFor();
    assert.equal(await rows.count(), 8, "two problems and six healthy ones");
    assert.equal(await rows.first().getAttribute("data-collector-status"), "failed");
    await page.click("#slCollectorMoreBtn");
    assert.equal(await rows.count(), 14);
    await page.selectOption("#slCollectorFilter", "failed");
    assert.equal(await rows.count(), 1);
    assert.match(page.url(), /collector=failed/);
    await page.click(".sl-tools summary >> visible=true");
    const [file] = await Promise.all([page.waitForEvent("download"), page.click("#slCollectorExportCsvBtn")]);
    const csv = require("node:fs").readFileSync(await file.path(), "utf8").trim().split("\n");
    assert.equal(csv.length, 2, csv.join("\n"));
    await page.fill("#slCollectorSearch", "없는 이름");
    await page.locator("#slCollectorList .fp-state button").click();
    await page.waitForFunction(() => document.querySelectorAll("#slCollectorList [data-collector-row]").length === 14);
    assert.ok(!/collector=|q=/.test(page.url()), page.url());
    assert.deepEqual(page.errors, []);
  },

  async "a refresh of the diagnostics keeps the chosen order and closes no detail"(browser, origin) {
    const page = await open(browser, origin, "/settings/diagnostics?view=status");
    const names = () => page.locator("#slDiagServiceTbody tr").evaluateAll((all) => all.map((tr) => tr.dataset.diagService));
    await page.locator("#slDiagServiceTbody [data-diag-service]").first().waitFor();
    await page.click("#slDiagServiceTable th:nth-child(2)");
    await page.click("#slDiagServiceTable th:nth-child(2)");
    const sorted = await names();
    await page.click("#slDiagRefreshBtn");
    await page.waitForFunction(() => !document.getElementById("slDiagRefreshBtn").disabled);
    assert.deepEqual(await names(), sorted);
    await page.locator("#slDiagServiceTbody tr").first().click();
    assert.ok((await drawerText(page)).length > 40);
    await closeDrawer(page);
    // The tool menu closes on Escape and on a click elsewhere.
    const menu = page.locator('[data-panel-id="settings-diagnostics"] .sl-tools');
    await menu.locator("summary").click();
    await page.keyboard.press("Escape");
    assert.equal(await menu.evaluate((m) => m.open), false);
    assert.match(page.url(), /settings\/diagnostics/);
    await menu.locator("summary").click();
    await page.click("#slDiagInfraTitle");
    assert.equal(await menu.evaluate((m) => m.open), false);
    assert.deepEqual([page.errors, page.changes], [[], []]);
  },

  async "a blocked outside path is one notice that stays read and goes away by itself"(browser, origin) {
    let items = [outsidePath("ai-model", "blocked", "no_answer"), outsidePath("azure-prices", "checking", "no_answer"), outsidePath("azure-people", "open", null)];
    const page = await open(browser, origin, "/settings/diagnostics?view=outbound", { [PATHS]: () => ({ items, core_reported: true }) });
    const reviews = () => page.evaluate(() => window.fdaiNotifications.list().filter((n) => n.reviewKey === "outbound-paths").map((n) => ({ title: n.title, read: !n.unread })));
    await page.waitForSelector('#slPathsList [data-path-id="ai-model"]');
    assert.deepEqual(await page.locator("#slPathsList [data-path-id]").evaluateAll((all) => all.map((r) => r.dataset.pathId)), ["ai-model", "azure-prices", "azure-people"]);
    assert.equal(await page.locator("#slDiagPathsBadge").innerText(), "1");
    assert.deepEqual(await reviews(), [{ title: "이름 ai-model: 외부 연결이 막혔습니다", read: false }]);
    await page.click("#fdaiNotifTrigger");
    await page.getByText("이름 ai-model: 외부 연결이 막혔습니다").first().click();
    const detail = await drawerText(page);
    for (const part of ["ai-model.example.com:443", "영향 ai-model", "응답이 없습니다", "TCP 443", "요청 내용 복사"]) assert.ok(detail.includes(part), `${part} in ${detail}`);
    await closeDrawer(page);
    await page.reload();
    await page.waitForSelector('#slPathsList [data-path-id="ai-model"]');
    assert.equal((await reviews())[0].read, true, "read stays read after a reload");
    items = [outsidePath("ai-model", "blocked", "name_not_found"), outsidePath("azure-people", "open", null)];
    await page.click("#slPathsReload");
    await page.waitForFunction(() => document.querySelector('[data-path-id="ai-model"]').innerText.includes("DNS 실패"));
    assert.match((await reviews())[0].title, /찾지 못합니다 \(DNS\)/);
    items = [outsidePath("ai-model", "open", null)];
    await page.click("#slPathsReload");
    await page.waitForFunction(() => document.getElementById("slDiagPathsBadge").hidden);
    assert.deepEqual(await reviews(), []);
    assert.deepEqual([page.errors, page.changes], [[], []]);
  },

  async "a failed reading of the outside paths does not close the notice"(browser, origin) {
    const answers = { [PATHS]: { items: [outsidePath("ai-model", "blocked", "refused")], core_reported: false } };
    const page = await open(browser, origin, "/settings/diagnostics?view=outbound", answers);
    await page.getByText("핵심 제어 서비스의 확인 결과가 없습니다").waitFor();
    answers[PATHS] = 503;
    await Promise.all([page.waitForResponse((r) => r.url().includes(PATHS) && r.status() === 503), page.click("#slPathsReload")]);
    await page.waitForTimeout(200);
    assert.equal(await page.evaluate(() => window.fdaiNotifications.list().filter((n) => n.reviewKey === "outbound-paths").length), 1);
    assert.deepEqual(page.errors, []);
  },

  async "the operation log filters, shows older lines and is for owners only"(browser, origin) {
    const asked = [];
    const line = (id, message, level = "error") => ({ id, at_ms: 1766966400000 + id * 1000, service: "core-control-plane", level, area: null, area_code: "agents", title: null, message, times: 1 });
    const body = (lines, more) => ({ lines, more, stored: true, retention_days: 7, hours: 24, services: [{ id: "core-control-plane", name: { ko: "핵심 제어 서비스", en: "Core control plane" } }], counts: [{ service: "core-control-plane", level: "error", count: 3, last_ms: 0 }] });
    const answers = { [LOG]: () => body([line(9, "same"), line(8, "same"), line(7, "other <b>x</b>")], true) };
    const page = await open(browser, origin, "/settings/diagnostics", answers);
    page.on("request", (r) => { if (r.url().includes(LOG)) asked.push(new URL(r.url()).searchParams.toString()); });
    await page.click('[data-diag-view="log"]');
    const rows = page.locator("#slLogList [data-log-id]");
    await rows.first().waitFor();
    assert.match(page.url(), /view=log/);
    assert.equal(await rows.count(), 2, "the same line twice is one row");
    assert.match(await rows.first().innerText(), /same \(2번\)/);
    assert.match(await rows.nth(1).innerText(), /<b>x<\/b>/);
    answers[LOG] = () => body([line(3, "older")], false);
    await page.locator("#slLogList .fp-button, #slLogList > button").last().click();
    await page.getByText("older").waitFor();
    assert.match(asked.at(-1), /before_ms=\d+&before_id=7/);
    await page.locator("#slLogLevels .fp-chip").nth(1).click();
    await page.selectOption("#slLogService", "core-control-plane");
    await page.fill("#slLogSearch", "old");
    await page.waitForResponse((r) => r.url().includes("q=old"));
    assert.match(asked.at(-1), /service=core-control-plane&level=error&q=old/);
    await rows.first().click();
    assert.match(await drawerText(page), /서비스가 남긴 원문[\s\S]*older/);
    await closeDrawer(page);
    answers[LOG] = 403;
    await page.click("#slLogReload");
    await page.getByText("소유자만 볼 수 있습니다").waitFor();
    // The tabs work with the arrow keys, and Back returns to the tab before.
    await page.locator('[data-diag-view="log"]').press("ArrowRight");
    assert.equal(await page.locator('[data-diag-view="health"]').getAttribute("aria-selected"), "true");
    await page.goBack();
    await page.waitForFunction(() => document.querySelector('[data-diag-view="log"]').getAttribute("aria-selected") === "true");
    assert.deepEqual([page.errors, page.changes], [[], []]);
  },

  async "the health check opens first, shows problems first and explains its code"(browser, origin) {
    const page = await open(browser, origin, "/settings/diagnostics", { [HEALTH_API]: HEALTH });
    const rows = page.locator("#slHealthList [data-check-id]");
    await rows.first().waitFor();
    assert.equal(await rows.count(), 13);
    assert.deepEqual((await rows.evaluateAll((all) => all.map((r) => r.dataset.checkId))).slice(0, 3), ["alerts", "database", "collection"]);
    assert.equal(await page.locator('[data-diag-view="health"]').getAttribute("aria-selected"), "true");
    assert.equal(await page.locator("#slDiagServiceTable").isVisible(), false);
    assert.equal(await page.locator("#slHealthCode").innerText(), HEALTH.code.text);
    await rows.first().click();
    const alerts = await drawerText(page);
    for (const part of ["WorkflowTriggerIsNotEnabled", "N21", "시험 알림을 보내세요", "연동 보기", "진단 파일 받기"]) assert.ok(alerts.includes(part), `${part} in ${alerts}`);
    assert.match(page.url(), /item=check%3Aalerts|item=check:alerts/);
    await closeDrawer(page);
    await page.getByRole("button", { name: "풀이" }).click();
    await page.locator(DRAWER).getByText("더 보기").click();
    const code = await drawerText(page);
    for (const part of HEALTH.code.parts) assert.ok(code.includes(part.meaning.ko), `${part.code} is missing: ${JSON.stringify(code)}`);
    await closeDrawer(page);
    // A link to one check opens it again, also in English.
    const linked = await open(browser, origin, "/settings/diagnostics?item=check:database", { [HEALTH_API]: HEALTH }, { locale: "en-US" });
    const english = await drawerText(linked);
    assert.match(english, /It grows by 412 MB a day/);
    assert.doesNotMatch(await linked.locator("#slHealthList").innerText() + english, /[가-힣]/);
    assert.ok(await linked.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    assert.deepEqual([page.errors, linked.errors, page.changes], [[], [], []]);
  },

  async "the diagnostic file is shown whole, downloaded as shown, and recorded"(browser, origin) {
    const page = await open(browser, origin, "/settings/diagnostics", { [HEALTH_API]: HEALTH, [FILE_API]: FILE, [`${FILE_API}/name`]: { name: "example payments" } });
    const sent = [];
    let recorded = true;
    await page.route(`**${FILE_API}/downloads`, (route) => {
      sent.push(route.request().postDataJSON());
      return route.fulfill({ json: { recorded } });
    });
    await page.locator("#slHealthList [data-check-id]").first().waitFor();
    await page.click("#slHealthFile");
    await page.locator("#slHealthDownload:not([disabled])").waitFor();
    const shown = await drawerText(page);
    for (const part of ["밖으로 보내지 않습니다", "가린 정보", "IP 주소"]) assert.ok(shown.includes(part), `${part} in ${shown}`);
    assert.equal(await page.locator(`${DRAWER} .sl-health-preview`).evaluate((e) => e.textContent), FILE.text);
    const [saved] = await Promise.all([page.waitForEvent("download"), page.click("#slHealthDownload")]);
    assert.equal(saved.suggestedFilename(), FILE.file_name);
    assert.equal(require("node:fs").readFileSync(await saved.path(), "utf8"), FILE.text);
    assert.deepEqual(sent, [{ hours: 24, sha256: FILE.sha256 }]);
    await page.getByText("감사 이력에 남겼습니다").first().waitFor();
    // With the database down the file is still handed out, and the screen says that no record was made.
    recorded = false;
    await Promise.all([page.waitForEvent("download"), page.click("#slHealthDownload")]);
    await page.getByText("감사 이력에 남기지 못했습니다").first().waitFor();
    await page.locator(".sl-health-alias input").fill("sub#1a2b3c4d");
    await page.locator(".sl-health-alias input").press("Enter");
    await page.getByText("example payments").waitFor();
    const [week] = await Promise.all([page.waitForRequest((r) => r.url().includes(`${FILE_API}?hours=168`)), page.locator(DRAWER).getByText("최근 7일").click()]);
    assert.ok(week);
    assert.deepEqual([page.errors, page.changes], [[], []]);
  },

  async "the health check is for owners only, and a failed reading can be tried again"(browser, origin) {
    const answers = { [HEALTH_API]: 403 };
    const page = await open(browser, origin, "/settings/diagnostics", answers);
    await page.locator("#slHealthList").getByText("소유자만 볼 수 있습니다").waitFor();
    assert.equal(await page.locator("#slHealthFile").isDisabled(), true);
    answers[HEALTH_API] = 503;
    await page.reload();
    const retry = page.locator("#slHealthList .fp-state button");
    await retry.waitFor();
    assert.equal(await page.locator("#slHealthFile").isDisabled(), false, "the file is still there when the check fails");
    answers[HEALTH_API] = HEALTH;
    await retry.click();
    await page.locator("#slHealthList [data-check-id]").first().waitFor();
    // A second check that fails keeps the first result.
    answers[HEALTH_API] = 503;
    await page.click("#slHealthReload");
    await page.getByText("이전 결과를 보여 드립니다").first().waitFor();
    assert.equal(await page.locator("#slHealthList [data-check-id]").count(), 13);
    assert.deepEqual([page.errors, page.changes], [[], []]);
  },

  async "a new installation without records claims nothing"(browser, origin) {
    const empty = { data: {}, measurement_status: "measured" };
    const pages = await Promise.all([
      open(browser, origin, "/settings/provision", { "/api/v1/operations/provision": empty }),
      open(browser, origin, "/settings/scope", { "/api/v1/operations/onboarding": empty, "/api/v1/settings/azure-scope": { measurement_status: "measured", scopes: [] }, "/api/v1/settings/discovery-readiness": { domains: [] } }),
      open(browser, origin, "/settings/environment", { "/api/v1/settings/environment": { ...empty, data: { collectors: [] } } }),
      open(browser, origin, "/settings/diagnostics?view=status", { "/api/v1/settings/diagnostics": { measurement_status: "measured", services: [], infrastructure: { components: [] } }, [PATHS]: { items: [], core_reported: false } }),
    ]);
    for (const page of pages) {
      await page.waitForFunction(() => document.querySelector(".panel-view:not([hidden]) .fp-figures") && !document.querySelector(".panel-view:not([hidden]) .sl-setup .cs-skeleton:not([hidden] *)"));
      const text = await page.locator(".panel-view:not([hidden]) .sl-setup").innerText();
      assert.doesNotMatch(text, /undefined|NaN|\[object|null/);
      assert.equal(await page.locator(".panel-view:not([hidden]) .sl-setup .fp-list .tone-live").count(), 0, text);
      assert.deepEqual(page.errors, []);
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
