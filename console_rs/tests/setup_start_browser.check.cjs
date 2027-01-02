// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check of "FDAI 준비하기": shipped shell, CSS and scripts against answers from here.
// Every change is caught and never leaves this process.
//
// Run: node console_rs/tests/setup_start_browser.check.cjs [--shots DIR]
// Exit codes: 0 = passed, 1 = failed, 2 = Playwright or its browser is missing.
const assert = require("node:assert/strict");
const path = require("node:path");
const { fewAtOnce, loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");

const HANGUL = /[가-힣]/;
const SUB = "11111111-2222-3333-4444-555555555555";
const PLACE = `/subscriptions/${SUB}/resourcegroups/rg-fdai`;
const SETUP = "/settings/scope?tab=setup";
const TEAMS = "https://example.api.powerplatform.com/workflows/1?sig=secret-value";
const SHOTS = process.argv.includes("--shots") ? process.argv[process.argv.indexOf("--shots") + 1] : "";

const role = (role_name, status = "satisfied", expected_scope_kind = "watched_scope") => ({ kind: "expected", role_name, status, expected_scope_kind });
/** The identities of two installations, so that the screen has to choose its own. */
const identity = (part, group, roles) => ({
  id: `installed-${part}@${group}`, entry_id: `installed-${part}`, installation: group, verification_status: "verified", role_diff_rows: roles,
  observed_instances: [{ name: `id-${part}-${group}`, principal_id: `p-${part}-${group}`, resource_group: group, resource_id: `/subscriptions/${SUB}/resourceGroups/${group}/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-${part}-${group}` }],
});
function estate(more) {
  const core = [role("Reader"), role("Monitoring Reader"), role("Cost Management Reader"), role("Security Reader"), role("Log Analytics Reader", "missing_required"), role("Key Vault Secrets User", "satisfied", "key_vault_secret")];
  return {
    role: "Owner", own: { sign_in: "managed_identity", place: PLACE }, scopes: [{ mode: "all" }], logs: { resources: null, entra: null, activity: { phase: "applied" } },
    causes: [{ code: "telemetry_silence_appservice" }, { code: "telemetry_silence_signinlogs" }], teams: {}, documents: 0, repositories: [], tokens: {}, writes: [], refuse: {}, broken: new Set(),
    identities: [identity("core", "rg-other", core.map((r) => ({ ...r, status: "satisfied" }))), identity("core", "rg-fdai", core), identity("console", "rg-fdai", [role("Log Analytics Reader"), role("Key Vault Secrets Officer", "satisfied", "key_vault_secret"), role("Logic App Contributor", "optional_not_assigned", "mail_connection")])],
    ...more,
  };
}
function answer(w, at) {
  const log = at.match(/settings\/logs\/(\w+)$/)?.[1];
  if (log) return { may_change: w.role === "Owner", last: w.logs[log] || null };
  switch (at) {
    case "/api/v1/settings/general": return { locale: w.lang };
    case "/api/v1/settings/azure-scope": return { status: "ready", scopes: w.scopes };
    case "/api/v1/operations/mandatory-monitoring-readiness": return { snapshot_kind: "live", console_summary: { causes: w.causes } };
    case "/api/v1/settings/integrations": return { a1_bidirectional: { teams: w.teams } };
    case "/api/v1/settings/integrations/mail-sign-in": case "/api/v1/settings/integrations/graph-mail": return { in_use: false };
    case "/api/v1/governance/documents": return { data: { user_documents_count: w.documents + w.repositories.reduce((n, r) => n + r.files.length, 0), documents: [] } };
    case "/api/v1/governance/knowledge": return { data: { repositories: { connections: w.repositories, tokens: w.tokens } } };
    case "/api/v1/settings/iam/identities": return { own: w.own, deployment_identities: { identities: w.identities } };
    case "/api/v1/settings/access-gaps": return { may_change: true, can_sign_in: true, missing: [{ key: "gap-1", role: "Log Analytics Reader", name: "id-core-rg-fdai", change: "grant", scope: PLACE, effect: ["원인을 찾지 못합니다.", "Causes are not found."], place: ["구독", "Subscription"], parts: [] }] };
    case "/api/v1/settings/firewall-needs": return { network: "azure", features: ["teams", "slack", "telegram", "mail-logic-app", "code-github", "code-gitlab", "code-azure-devops"].map((id) => ({ id, name_ko: id, name_en: id, hosts: [`${id}.example.com`], testable: false })) };
    case "/api/v1/overview/subscriptions": return { measurement_status: "measured", subscriptions: [{ id: SUB, name: "sub-main" }], products: [] };
    case "/api/v1/operations/onboarding": case "/api/v1/settings/onboarding": return null;
    default: return null;
  }
}
function change(w, at, body) {
  const name = at.split("/").pop();
  if (w.refuse[name]) return [w.refuse[name].status, { error: { code: w.refuse[name].code, message: w.refuse[name].message } }];
  if (name === "teams-config") { w.teams = { webhook_configured: true, channel_name: "ops" }; return [200, { ok: true }]; }
  if (name === "teams-send-test") return [200, { ok: true }];
  if (name === "analyze-upload") return [200, { data: { filename: body.filename, format: "md", suggested_title: body.filename, collection: body.collection, blocks: [], markdown: "# a", artifact_sha256: "0" } }];
  if (name === "commit-upload") { w.documents += 1; return [200, { persisted: true }]; }
  if (name === "repositories") { const r = { repository: body.repository, files: ["a.md", "b.md"], failure: null }; w.repositories = [r]; return [200, { saved: true, data: r }]; }
  return [200, {}];
}

async function open(browser, origin, { at = SETUP, world = estate(), lang = "ko", width = 1440, theme = "light", without = [] } = {}) {
  world.lang = lang;
  const context = await browser.newContext({ viewport: { width, height: 900 }, locale: lang === "en" ? "en-US" : "ko-KR", colorScheme: theme, serviceWorkers: "block", reducedMotion: "reduce" });
  const page = await context.newPage();
  page.setDefaultTimeout(12000);
  page.setDefaultNavigationTimeout(45000);
  Object.assign(page, { errors: [], world });
  page.on("pageerror", (e) => page.errors.push(e.message));
  await page.addInitScript((t) => localStorage.setItem("fdai-mockup-theme", t), theme);
  // The screens that an edition leaves out.
  if (without.length) await page.addInitScript((ids) => Object.defineProperty(window, "fdaiIsPanelDisabled", { get: () => (id) => ids.includes(id), set() {} }), without);
  page.on("request", (r) => { if (r.url().includes("/api/v1/governance/")) (page.governance ||= []).push(r.url()); });
  await page.route((u) => u.pathname.startsWith("/api/v1/") && !/stream|pulse/.test(u.pathname), async (route) => {
    const request = route.request(), url = new URL(request.url()), where = decodeURIComponent(url.pathname);
    const send = (status, json) => route.fulfill({ status, json }).catch(() => {});
    if (request.method() !== "GET") {
      let body = null;
      try { body = request.postDataJSON(); } catch (_e) { /* not JSON */ }
      world.writes.push({ path: where, body });
      return send(...change(world, where, body));
    }
    if (world.broken.has(where)) return send(503, { error: "down" });
    const got = answer(world, where);
    return got ? send(200, got) : route.fallback().catch(() => {});
  });
  await page.goto(origin + at, { waitUntil: "domcontentloaded" });
  return page;
}
const card = (page, key) => page.locator(`[data-ss-card="${key}"]`);
const says = (page, key, text) => page.waitForFunction(([k, want]) => document.querySelector(`[data-ss-card="${k}"]`)?.textContent.includes(want), [key, text]);
const toggle = (page, key) => card(page, key).locator(".ss-toggle").click();
const done = async (page) => { assert.deepEqual(page.errors, []); await page.context().close(); };
const shot = async (page, name) => { if (SHOTS) await page.screenshot({ path: path.join(SHOTS, `${name}.png`), fullPage: true }); };

const SCENARIOS = {
  async "the accounts of this installation, with a missing permission that stops nothing"(browser, origin) {
    const page = await open(browser, origin);
    await says(page, "sub", "관리 ID id-core-rg-fdai");
    await says(page, "logs", "권한 없음");
    await toggle(page, "sub");
    await says(page, "sub", "Cost Management Reader");
    await says(page, "sub", "sub-main");
    assert.equal(await card(page, "sub").getByText("권한 있음").count(), 1);
    assert.match(await card(page, "sub").getByRole("link", { name: /Azure Portal/ }).getAttribute("href"), /^https:\/\/portal\.azure\.com\/.*id-core-rg-fdai/i);
    assert.doesNotMatch(await card(page, "sub").textContent(), /rg-other/);
    await toggle(page, "logs");
    await says(page, "logs", "Log Analytics Reader 없음");
    await says(page, "logs", "내 Azure 로그인");
    await shot(page, "logs");
    assert.equal(await card(page, "logs").getByRole("button", { name: "앱 · Key Vault · AI 서비스 기록: 켜기" }).isEnabled(), true);
    await card(page, "logs").getByRole("button", { name: "권한 주기" }).click();
    await page.getByText("부족한 권한: Log Analytics Reader").first().waitFor();
    await done(page);
  },
  async "logs open the setup window"(browser, origin) {
    const page = await open(browser, origin);
    await says(page, "logs", "세 가지 기록 중 1가지를 받습니다");
    await page.evaluate(() => { window.opened = []; window.open = (...a) => { window.opened.push(a[0]); return {}; }; });
    await toggle(page, "logs");
    await card(page, "logs").getByRole("button", { name: /로그인 · 관리자 기록/ }).click();
    assert.deepEqual(await page.evaluate(() => window.opened), ["/setup/logs?item=entra&lang=ko"]);
    page.world.logs.entra = { phase: "applied" };
    await page.evaluate(() => (window.kept = new BroadcastChannel("fdai-log-setup")).postMessage({ item: "entra", phase: "applied" }));
    await says(page, "logs", "세 가지 기록 중 2가지를 받습니다");
    await done(page);
  },
  async "Teams: wrong address, refused, connected and tested"(browser, origin) {
    const page = await open(browser, origin);
    await toggle(page, "alerts");
    const address = card(page, "alerts").getByLabel("Teams 웹훅 주소"), go = card(page, "alerts").getByRole("button", { name: "연결하고 시험 메시지 보내기" });
    await go.click();
    await says(page, "alerts", "웹훅 주소를 붙여넣으세요.");
    await address.fill("https://teams.microsoft.com/l/channel/1");
    await says(page, "alerts", "채널 링크입니다");
    await go.click();
    assert.equal(page.world.writes.length, 0);
    page.world.refuse["teams-config"] = { status: 503, code: "x" };
    await address.fill(TEAMS);
    await go.click();
    await says(page, "alerts", "넣은 내용은 그대로 두었습니다");
    // Another choice and back keeps what was typed.
    await card(page, "alerts").getByText("Slack", { exact: true }).click();
    await says(page, "alerts", "관리 ID를 쓰지 않음");
    await card(page, "alerts").getByText("Teams", { exact: true }).click();
    assert.equal(await address.inputValue(), TEAMS);
    page.world.refuse = {};
    await go.click();
    await says(page, "alerts", "Teams에 시험 메시지를 보냈습니다.");
    assert.deepEqual(page.world.writes.slice(-2).map((x) => x.path.split("/").pop()), ["teams-config", "teams-send-test"]);
    assert.ok(!(await page.content()).includes("secret-value"));
    await shot(page, "alerts");
    await card(page, "alerts").getByText("메일", { exact: true }).click();
    await says(page, "alerts", "Logic App이 이 계정만 받습니다");
    await says(page, "alerts", "Logic App Contributor 아직 없음");
    await card(page, "alerts").getByRole("button", { name: "메일 연결하기" }).click();
    await page.waitForURL("**/settings/integrations**");
    await done(page);
  },
  async "a failed test message says what to do and can be sent again"(browser, origin) {
    const page = await open(browser, origin, { world: estate({ teams: { webhook_configured: true, channel_name: "ops" }, refuse: { "teams-send-test": { status: 502, code: "timeout" } } }) });
    await says(page, "alerts", "Teams (ops)");
    await toggle(page, "alerts");
    await card(page, "alerts").getByRole("button", { name: "시험 메시지 보내기" }).click();
    await card(page, "alerts").getByRole("button", { name: "다시 보내기" }).waitFor();
    await done(page);
  },
  async "documents: each file is stored, and a refused one is named"(browser, origin) {
    const page = await open(browser, origin);
    await toggle(page, "docs");
    await card(page, "docs").getByRole("button", { name: "올리기" }).click();
    await says(page, "docs", "파일을 먼저 고르세요.");
    await card(page, "docs").getByLabel("파일", { exact: true }).setInputFiles([{ name: "runbook.md", mimeType: "text/markdown", buffer: Buffer.from("# a") }, { name: "big.md", mimeType: "text/markdown", buffer: Buffer.alloc(4 * 1024 * 1024 + 1) }]);
    await card(page, "docs").getByRole("button", { name: "올리기" }).click();
    await says(page, "docs", "문서 1건을 올렸습니다.");
    await says(page, "docs", "big.md: 4MB보다 큽니다");
    await says(page, "docs", "올린 문서 1건을 근거로 씁니다");
    await page.waitForFunction(() => /우리 회사 절차대로 답하기가능/.test(document.getElementById("slStartCan").textContent));
    await done(page);
  },
  async "repository: refused with its reason, then connected, and not counted as an uploaded document"(browser, origin) {
    const page = await open(browser, origin, { world: estate({ refuse: { repositories: { status: 422, code: "not_found" } } }) });
    await toggle(page, "repo");
    const name = card(page, "repo").getByLabel("저장소", { exact: true });
    await name.fill("octo/runbooks");
    await card(page, "repo").getByLabel(/비공개 저장소/).check();
    await says(page, "repo", "저장된 GitHub 읽기 토큰이 없습니다");
    await card(page, "repo").getByText("GitLab", { exact: true }).click();
    await says(page, "repo", "저장된 GitLab 읽기 토큰이 없습니다");
    await card(page, "repo").getByRole("button", { name: "읽어 보고 연결" }).click();
    await card(page, "repo").locator("small.is-bad").waitFor();
    assert.equal(await name.inputValue(), "octo/runbooks");
    page.world.refuse = {};
    await card(page, "repo").getByRole("checkbox", { name: /코드도 읽습니다/ }).uncheck();
    await card(page, "repo").getByRole("button", { name: "읽어 보고 연결" }).click();
    await says(page, "repo", "저장소를 연결하고 문서 2건을 가져왔습니다.");
    await says(page, "docs", "연결 안 함");
    const tries = page.world.writes.filter((w) => w.path.endsWith("/repositories"));
    assert.deepEqual(tries.map((w) => w.body.with_code), [true, false], "the code is read only when the person leaves the box checked");
    await done(page);
  },
  async "an edition without documents and repositories neither shows nor asks for them"(browser, origin) {
    const without = ["documents", "knowledge", "repositories"];
    const page = await open(browser, origin, { without, world: estate({ broken: new Set(["/api/v1/governance/documents", "/api/v1/governance/knowledge"]) }) });
    await says(page, "sub", "지켜봅니다");
    assert.deepEqual(await page.locator("[data-ss-card]").evaluateAll((all) => all.map((c) => c.dataset.ssCard)), ["sub", "logs", "alerts"]);
    assert.doesNotMatch(await page.locator("#slStartCan").textContent(), /절차|미측정/);
    assert.deepEqual(page.governance || [], []);
    await done(page);
  },
  async "check questions go to the real chat"(browser, origin) {
    const page = await open(browser, origin);
    await toggle(page, "sub");
    await page.evaluate(() => { window.asked = []; window.fdaiOpenChatWithPrompt = (...a) => window.asked.push(a); });
    await card(page, "sub").getByRole("button", { name: "지금 상태가 나쁜 리소스를 알려줘" }).click();
    assert.deepEqual(await page.evaluate(() => window.asked), [["지금 상태가 나쁜 리소스를 알려줘", { autoSend: true }]]);
    await done(page);
  },
  async "tabs, menu, old addresses and back"(browser, origin) {
    const page = await open(browser, origin, { at: "/settings/scope" });
    const on = () => page.evaluate(() => [document.querySelector("#slScopeTabs .is-active").dataset.scopeTab, document.querySelector("#slUnifiedNav .is-active").dataset.scopeOpen || "scope", document.getElementById("activePanelTitle").textContent, location.search]);
    await page.waitForFunction(() => window.fdaiSettingsSetupStart && !document.querySelector("#slScopeTabs").closest(".panel-view").hidden);
    assert.deepEqual(await on(), ["scope", "scope", "관제 범위", ""]);
    await page.locator('[data-scope-open="setup"]').click();
    await says(page, "sub", "구독 1개를 지켜봅니다");
    assert.deepEqual(await on(), ["setup", "setup", "FDAI 준비하기", "?tab=setup"]);
    await page.goBack();
    await page.waitForFunction(() => document.querySelector("#slScopeTabs .is-active").dataset.scopeTab === "scope");
    await page.locator('#slUnifiedNav [data-sl-nav="settings-iam"]').click();
    await page.waitForURL("**/settings/iam**");
    await page.locator('[data-scope-open="setup"]').click();
    await page.waitForURL("**/settings/scope?tab=setup");
    assert.deepEqual((await on()).slice(0, 2), ["setup", "setup"]);
    await done(page);
    const old = await open(browser, origin, { at: "/settings/provision?view=onboarding" });
    await old.waitForURL("**/settings/scope?tab=setup");
    await says(old, "sub", "구독 1개를 지켜봅니다");
    await old.locator("#slOnbFold > summary").click();
    await old.locator("#slOnbIncompleteToggleBtn").waitFor();
    await done(old);
  },
  async "a person who is not an owner sees everything and can ask the owner"(browser, origin) {
    const page = await open(browser, origin, { world: estate({ role: "Reader" }) });
    await toggle(page, "alerts");
    await says(page, "alerts", "소유자만 연결할 수 있습니다.");
    assert.equal(await card(page, "alerts").locator("form").count(), 0);
    await says(page, "alerts", "연결에 쓰는 계정과 권한");
    await done(page);
  },
  async "a computer instead of an installation, an unknown installation and failed answers"(browser, origin) {
    const local = await open(browser, origin, { world: estate({ own: { sign_in: "azure_cli", place: null } }) });
    await says(local, "sub", "관리 ID 대신 이 컴퓨터의 Azure 로그인");
    await done(local);
    const unknown = await open(browser, origin, { world: estate({ own: { sign_in: "managed_identity", place: null } }) });
    await says(unknown, "sub", "관리 ID 확인 못 함");
    await toggle(unknown, "sub");
    await says(unknown, "sub", "필요한 역할: Reader, Monitoring Reader");
    await done(unknown);
    const broken = await open(browser, origin, { world: estate({ broken: new Set(["/api/v1/settings/azure-scope", "/api/v1/settings/iam/identities", "/api/v1/governance/documents"]) }) });
    await says(broken, "sub", "지금 상태를 불러오지 못했습니다");
    await says(broken, "docs", "미측정");
    await done(broken);
  },
  async "English, phone width and dark theme"(browser, origin) {
    for (const [key, width, theme] of [["sub", 1440, "dark"], ["logs", 390, "light"], ["alerts", 390, "dark"], ["docs", 990, "light"], ["repo", 390, "light"]]) {
      const page = await open(browser, origin, { at: `${SETUP}&open=${key}`, lang: "en", width, theme });
      await says(page, key, "Accounts and permissions");
      await page.waitForFunction(() => !document.querySelector(".ss-need .fp-loading"));
      await page.locator("#slOnbFold > summary").click();
      const all = `${await page.locator(".ss-screen").innerText()} ${await page.locator("#slOnbFold > summary, #slOnbFold .ss-fold-tools").allInnerTexts()}`;
      assert.doesNotMatch(all, HANGUL, `${key}: ${all.match(/.{0,30}[가-힣].{0,30}/)?.[0]}`);
      assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1), `${key} is wider than the window`);
      await shot(page, `en-${key}-${width}-${theme}`);
      await done(page);
    }
  },
  async "the dashboard names what is left, only for people who can connect it"(browser, origin) {
    const page = await open(browser, origin, { at: "/overview/dashboard" });
    await page.locator("#ovDashSetupList a").first().waitFor();
    assert.match(await page.locator("#ovDashSetup").innerText(), /로그[\s\S]*알림 받을 곳[\s\S]*운영 문서[\s\S]*코드 저장소/);
    assert.equal(await page.locator("#ovDashSetupList a").first().getAttribute("href"), "/settings/scope?tab=setup&open=logs");
    await page.locator("#ovDashSetup").scrollIntoViewIfNeeded();
    if (SHOTS) await page.locator("#ovDashSetup").screenshot({ path: path.join(SHOTS, "dashboard-card.png") });
    await shot(page, "dashboard");
    await page.locator("#ovDashSetupHide").click();
    assert.equal(await page.locator("#ovDashSetup").isVisible(), false);
    await done(page);
    const reader = await open(browser, origin, { at: "/overview/dashboard", world: estate({ role: "Reader" }) });
    await reader.waitForResponse((r) => r.url().endsWith("/governance/knowledge"));
    await reader.waitForTimeout(500);
    assert.equal(await reader.locator("#ovDashSetup").isVisible(), false);
    await done(reader);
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
