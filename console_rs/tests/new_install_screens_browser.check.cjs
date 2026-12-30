// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check for the screens a new installation shows first: shipped shell, CSS and scripts.
// Every API of the harness answers 503 unless a scenario gives an answer.
//
// Run: node console_rs/tests/new_install_screens_browser.check.cjs
// Exit codes: 0 = passed, 1 = failed.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { fewAtOnce, loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");

const NOTICE = fs.readFileSync(path.join(__dirname, "../templates/components/licensing-watermark.html"), "utf8");
const SERVICES = ["core-control-plane", "operator-service", "fdai-console-v1", "ingress", "scheduler", "read-model"];

async function open(browser, origin, url, { locale = "ko-KR", width = 1440, height = 900, answers = {} } = {}) {
  const context = await browser.newContext({ viewport: { width, height }, locale });
  const page = await context.newPage();
  page.setDefaultTimeout(15000);
  page.setDefaultNavigationTimeout(45000);
  for (const [pattern, json] of Object.entries(answers)) await page.route(pattern, (route) => route.fulfill({ json }));
  await page.goto(`${origin}${url}`);
  return page;
}

// Text whose box reaches under the notice although no scroll area ends above it.
const UNDER_NOTICE = () => {
  const notice = document.getElementById("fdai-licensing-watermark");
  const top = notice.getBoundingClientRect().top;
  const seen = (e) => e.checkVisibility({ opacityProperty: true, visibilityProperty: true });
  return [...document.querySelectorAll("body *")].filter((e) => {
    if (notice.contains(e) || e.childElementCount || !seen(e)) return false;
    const box = e.getBoundingClientRect();
    if (!box.width || !box.height || box.bottom <= top + 1 || box.top >= innerHeight) return false;
    for (let p = e.parentElement; p; p = p.parentElement) {
      if (getComputedStyle(p).overflowY !== "visible" && p.getBoundingClientRect().bottom <= top + 1) return false;
    }
    return true;
  }).slice(0, 5).map((e) => `${e.tagName}.${e.className}: ${e.textContent.trim().slice(0, 40)}`);
};

const SCENARIOS = {
  async "diagnostics says why there are no rows, and shows one row per service"(browser, origin) {
    const failed = await open(browser, origin, "/settings/diagnostics?view=status");
    await failed.waitForFunction(() => {
      const body = document.getElementById("slDiagServiceTbody");
      return body && body.rows.length === 1 && !/불러오는 중/.test(body.innerText);
    });
    const services = SERVICES.map((service, i) => ({ service, port: 8000 + i, status: "healthy", http_status: 200, p95_ms: 5 }));
    const page = await open(browser, origin, "/settings/diagnostics?view=status", {
      answers: { "**/api/v1/settings/diagnostics**": { source: "test", measurement_status: "measured", services, summary: {}, probes: [] } },
    });
    await page.waitForFunction((n) => document.querySelectorAll("#slDiagServiceTbody tr[data-diag-service]").length === n, SERVICES.length);
    assert.equal(await page.locator("#slDiagServiceTbody").getByText("불러오는 중").count(), 0);
    await page.setViewportSize({ width: 390, height: 844 });
    const wrap = page.locator(".table-wrap:has(> #slDiagServiceTable)");
    assert.ok(await wrap.evaluate((e) => e.getBoundingClientRect().right <= innerWidth && e.scrollWidth > e.clientWidth), "on a phone the table scrolls inside the screen");
  },
  async "lists that cannot be read do not stay on loading"(browser, origin) {
    const gateway = await open(browser, origin, "/labs/agent-gateway");
    await gateway.waitForFunction(() => !/불러오는 중/.test(document.querySelector('.panel-view[data-panel-id="agent-gateway"]').textContent));
    const chat = await open(browser, origin, "/chat");
    await chat.waitForFunction(() => /연결 상태를 확인하지 못함/.test(document.body.innerText) && !/연결 확인 중/.test(document.body.innerText));
    const audit = await open(browser, origin, "/evidence/audit");
    await audit.waitForFunction(() => /연결할 수 없습니다/.test(document.getElementById("evAuditLeadText").textContent));
  },
  async "the chat start card counts Azure resources as the dashboard does"(browser, origin) {
    const counts = { ontology_resources: 352, resource_instances: 62, active_incidents: 0, hil_pending: 0, audit_log: 1 };
    const page = await open(browser, origin, "/chat", {
      answers: { "**/api/v1/chat/health**": { measurement_state: "measured", model_connected: true, counts } },
    });
    await page.waitForFunction(() => /^62/.test(document.getElementById("kpiResourcesVal")?.textContent || ""));
  },
  async "a browser that never chose a language gets the one it asks for"(browser, origin) {
    for (const [locale, lang] of [["en-US", "en"], ["ko-KR", "ko"], ["fr-FR", "ko"]]) {
      const page = await open(browser, origin, "/overview/dashboard", { locale });
      await page.waitForFunction((l) => window.fdaiV1I18n && document.documentElement.lang === l, lang);
      await page.context().close();
    }
  },
};
for (const [width, height] of [[1440, 900], [993, 641], [390, 844]]) {
  SCENARIOS[`the activation notice covers nothing at ${width}x${height}`] = async (browser, origin) => {
    for (const url of ["/overview/dashboard", "/evidence/audit", "/chat", "/settings/general"]) {
      const page = await open(browser, origin, url, { width, height });
      await page.evaluate((html) => document.body.insertAdjacentHTML("afterbegin", html), NOTICE);
      await page.waitForTimeout(1500);
      assert.deepEqual(await page.evaluate(UNDER_NOTICE), [], `${url} before the notice is in the top layer`);
      await page.evaluate(() => {
        const notice = document.getElementById("fdai-licensing-watermark");
        notice.popover = "manual";
        notice.showPopover();
      });
      assert.ok(await page.locator("#fdai-licensing-watermark").isVisible(), "the notice stays visible");
      assert.deepEqual(await page.evaluate(UNDER_NOTICE), [], url);
      // An open dialog ends above the notice too.
      const covered = await page.evaluate(() => {
        const dialog = Object.assign(document.createElement("dialog"), { innerHTML: "<div style='height:3000px'></div>" });
        document.body.append(dialog);
        dialog.showModal();
        return dialog.getBoundingClientRect().bottom - document.getElementById("fdai-licensing-watermark").getBoundingClientRect().top;
      });
      assert.ok(covered <= 1, `a dialog reaches ${covered}px under the notice on ${url}`);
      await page.context().close();
    }
  };
}

async function run() {
  const playwright = loadPlaywright();
  if (!playwright) {
    console.error("playwright is not installed; set NODE_PATH to a checkout that has it");
    return 1;
  }
  const server = await startServer({ runtimeAssets: true });
  const origin = `http://127.0.0.1:${server.address().port}`;
  const browser = await playwright.chromium.launch();
  let failed = 0;
  await fewAtOnce(Object.entries(SCENARIOS), async ([name, scenario]) => {
    try {
      await scenario(browser, origin);
      console.log(`ok - ${name}`);
    } catch (error) {
      failed += 1;
      console.error(`not ok - ${name}\n${error.stack}`);
    }
  });
  await browser.close();
  server.closeAllConnections();
  server.close();
  return failed ? 1 : 0;
}

run().then((code) => process.exit(code));
