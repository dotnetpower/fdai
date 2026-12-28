// Real-browser check for the loading state of the operating rules screen: shipped shell, CSS and
// scripts. Every API answers 503 unless a scenario holds it back or gives an answer.
//
// Run: node console_rs/tests/rules_loading_browser.check.cjs
// Exit codes: 0 = passed, 1 = failed, 2 = Playwright or its browser is missing.
const assert = require("node:assert/strict");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");

const FAILED_TEXT = /불러오지 못했습니다|미측정/;
const measured = (data) => ({ measurement_state: "measured", source: "test", data });
const FRAMEWORK = { key: "mcsb", rail_key: "fw-mcsb", title_ko: "MCSB 보안", title_en: "MCSB", total: 86, sampled: 86, auto_violated: 8, interview_required: 72 };
const ANSWERS = {
  summary: ["**/api/v1/governance/frameworks/summary*", measured({ totals: { framework_count: 12, total_controls: 86, auto_violated: 8, interview_required: 72, not_in_scope: 0 }, frameworks: [FRAMEWORK] })],
  advisor: ["**/api/v1/advisor/overview*", { overall_score_pct: 43.1, summary: { active_recommendations: 32 } }],
  posture: ["**/api/v1/governance/security/posture*", measured({ msrc_csaf: { total_cves: 14427, runtime_detected_unique_cves: 279, exploited_count: 1871 } })],
  rules: [/\/api\/v1\/governance\/rules\?/, measured({ rules: [], total: 8635, filtered_total: 0, summary: { total: 8635, enabled_count: 117, disabled_count: 8518, mandatory_count: 100 } })],
};

// Holds the named answers until the scenario releases them.
async function open(browser, origin, { query = "", held = [], locale = "ko-KR", reducedMotion = "no-preference", scripts = true } = {}) {
  const context = await browser.newContext({ viewport: { width: 1440, height: 1000 }, locale, reducedMotion });
  const page = await context.newPage();
  page.setDefaultTimeout(10000);
  page.errors = [];
  page.on("pageerror", (error) => page.errors.push(error.message));
  page.release = {};
  for (const name of held) {
    const [pattern, json] = ANSWERS[name];
    const gate = new Promise((resolve) => { page.release[name] = resolve; });
    await page.route(pattern, async (route) => {
      const failed = await gate;
      await route.fulfill(failed ? { status: 503, json: { error: "test" } } : { json }).catch(() => {});
    });
  }
  // The deployed server adds this script to the page; the harness server does not.
  await page.route("**/governance/rules*", async (route) => {
    if (route.request().resourceType() !== "document") return route.fallback();
    const response = await route.fetch();
    const html = await response.text();
    const body = scripts
      ? html.replace("</body>", '<script defer src="/assets/fdai-advisor-inline.js"></script></body>')
      : html.replace(/<script\b[\s\S]*?<\/script>/g, "");
    return route.fulfill({ response, body });
  });
  await page.goto(`${origin}/governance/rules${query}`, { waitUntil: "commit" });
  return page;
}

const visible = (page, selector) => page.locator(selector).filter({ visible: true }).count();
const text = (page, selector) => page.locator(selector).innerText();
const TILES = "#govOverviewKpiStrip .cs-kpi-tile";
const ready = (page) => page.waitForSelector("#govRulesShell[data-rules-ready]");

const SCENARIOS = {
  async "the page carries a skeleton before any script runs"(browser, origin) {
    const page = await open(browser, origin, { scripts: false });
    await page.waitForSelector("#govRulesBootSkeleton .cs-skeleton");
    assert.ok(await visible(page, "#govRulesSideRail .cs-skeleton") > 0);
    assert.equal(await visible(page, "#tbl-rules"), 0, "no empty rule list");
    assert.ok((await page.locator("#govRulesBootSkeleton").boundingBox()).width > 900, "it fills the main column");
  },
  async "waiting is never shown as a failure, and each answer fills its own part"(browser, origin) {
    const page = await open(browser, origin, { held: Object.keys(ANSWERS) });
    await ready(page);
    await page.waitForSelector(TILES);
    await page.waitForTimeout(600);
    assert.equal(await visible(page, "#govRulesBootSkeleton"), 0);
    assert.doesNotMatch(await text(page, "#govRulesOverviewPane"), FAILED_TEXT);
    for (let i = 0; i < 4; i += 1) assert.equal(await page.locator(TILES).nth(i).locator(".cs-kpi-val .cs-skeleton").count(), 1, `tile ${i}`);
    assert.equal(await visible(page, "#govOverviewFwDistList .gov-fw-dist-row.is-pending"), 6);
    const top = async () => (await page.locator(".gov-overview-grid-2").boundingBox()).y;
    const before = await top();

    page.release.summary();
    await page.waitForSelector("#govOverviewFwDistList button.gov-fw-dist-row");
    assert.match(await page.locator(TILES).nth(1).innerText(), /86/);
    assert.equal(await page.locator(TILES).nth(3).locator(".cs-kpi-val .cs-skeleton").count(), 1, "the advisor tile still waits");
    assert.ok(await top() <= before, "nothing is pushed down");
    page.release.advisor();
    await page.waitForFunction((s) => /43\.1%/.test(document.querySelectorAll(s)[3].innerText), TILES);
    page.release.posture();
    await page.waitForFunction((s) => /14,427/.test(document.querySelectorAll(s)[2].innerText), TILES);
    page.release.rules();
    await page.waitForFunction(() => !document.querySelector("#govRulesOverviewPane .cs-skeleton, #govRulesSideRail .cs-skeleton"));
    assert.match(await text(page, "#govTabCountRules"), /8,635/);
    assert.deepEqual(page.errors, []);
  },
  async "a request that fails ends its skeleton and says so"(browser, origin) {
    const page = await open(browser, origin, { held: Object.keys(ANSWERS) });
    await ready(page);
    await page.waitForSelector(TILES);
    Object.values(page.release).forEach((release) => release(true));
    await page.waitForFunction(() => !document.querySelector("#govRulesOverviewPane .cs-skeleton, #govRulesSideRail .cs-skeleton"));
    assert.match(await text(page, "#govOverviewFwDistList"), /불러오지 못했습니다/);
    assert.match(await text(page, "#govOverviewKpiStrip"), /미측정/);
    assert.deepEqual(page.errors, []);
  },
  async "the rule list waits with placeholder rows, then shows its result or its failure"(browser, origin) {
    for (const failed of [false, true]) {
      const page = await open(browser, origin, { query: "?framework=rules-all", held: ["rules"] });
      await ready(page);
      await page.waitForSelector("#govRulesTbody .gov-skel-row");
      assert.equal(await page.locator("#govRulesTbody").getAttribute("aria-busy"), "true");
      assert.equal(await visible(page, "#govRulesVisualSummary .cs-skeleton"), 4);
      page.release.rules(failed);
      await page.waitForFunction(() => !document.querySelector("#govRulesCatalogPane .cs-skeleton"));
      assert.equal(await page.locator("#govRulesTbody").getAttribute("aria-busy"), "false");
      assert.equal(await page.locator("#govRulesTbody tr").count(), 1);
      if (failed) assert.match(await text(page, "#govRulesTbody"), /미측정/);
    }
  },
  async "the other tabs do not keep a skeleton after a failure"(browser, origin) {
    for (const [query, pane] of [["mcsb", "#govFrameworkPane"], ["sec-cves", "#govSecurityVulnPane"], ["adv-waf", "#govAdvisorWafPane"]]) {
      const page = await open(browser, origin, { query: `?framework=${query}` });
      await ready(page);
      await page.waitForFunction((s) => {
        const host = document.querySelector(s);
        return !host.hidden && !host.querySelector(".cs-skeleton") && /불러오지 못했습니다|불러올 수 없습니다|미측정/.test(host.innerText);
      }, pane);
    }
  },
  async "reduced motion keeps the shape and stops the shimmer"(browser, origin) {
    const page = await open(browser, origin, { held: ["summary"], reducedMotion: "reduce" });
    await ready(page);
    const row = page.locator("#govOverviewFwDistList .cs-skeleton").first();
    await row.waitFor();
    assert.equal(await row.evaluate((e) => getComputedStyle(e).animationName), "none");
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
