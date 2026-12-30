// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check for the Settings "Azure scope" onboarding flow. It assembles the shipped
// settings template from its @include manifest, serves it with the shipped shared CSS and shell
// from a loopback-only server at the real route (/settings/provision?view=onboarding), and drives
// headless Chromium through Playwright.
//
// Run: node console_rs/tests/azure_scope_browser.check.cjs
// Optional: FDAI_AZURE_SCOPE_SHOTS=<dir> writes PNG captures of each representative state.
// Optional: FDAI_AZURE_SCOPE_ORIGIN=http://127.0.0.1:5290 drives the page and assets served by a
// running console-v1 binary instead of the in-process template server.
// Exit codes: 0 = every assertion passed, 1 = an assertion failed, 2 = needs-infrastructure
// (Playwright or its Chromium build is not installed). It is intentionally not a `*.test.cjs`
// file so that `node --test` never reports a missing browser as a pass.
//
// The azure-scope APIs are fixtures answered by request interception with generic synthetic
// values; every other API answers 503. This validates the shipped template, script and CSS in a
// real engine. It does not validate the Rust handlers, Azure, or an authenticated Console session.
const http = require("node:http");
const fs = require("node:fs");
const path = require("node:path");

const ROOT = path.join(__dirname, "..");
const SHOTS = process.env.FDAI_AZURE_SCOPE_SHOTS || "";
// Loopback origin of an already running console-v1 server. Only loopback is accepted, and the
// azure-scope APIs stay fixtures, so the run reads the served page and assets and writes nothing.
const LIVE_ORIGIN = (() => {
  const value = (process.env.FDAI_AZURE_SCOPE_ORIGIN || "").replace(/\/+$/, "");
  if (!value) return "";
  if (!/^http:\/\/(127\.0\.0\.1|localhost):\d{2,5}$/.test(value)) {
    console.error("FDAI_AZURE_SCOPE_ORIGIN must be a loopback http origin such as http://127.0.0.1:5290");
    process.exit(2);
  }
  return value;
})();
const SUB_A = "00000000-0000-0000-0000-000000000001";
const SUB_B = "00000000-0000-0000-0000-000000000002";
const SUB_C = "00000000-0000-0000-0000-000000000003";
const SUB_D = "00000000-0000-0000-0000-000000000004";
const SUB_E = "00000000-0000-0000-0000-000000000005";
const SUB_F = "00000000-0000-0000-0000-000000000006";
// Role fields mirror the backend projection: a measured role carries its level, an unmeasured
// one stays null, and a read-only or not-enabled subscription is returned as not selectable.
const SUBSCRIPTIONS = [
  { subscriptionId: SUB_A, displayName: "example-platform", state: "Enabled", selectable: true, unavailableReason: null, role: "Owner", roleLevel: "owner", roleStatus: "measured", roleReason: null },
  { subscriptionId: SUB_B, displayName: "example-workloads", state: "Enabled", selectable: true, unavailableReason: null, role: null, roleLevel: null, roleStatus: "not-measured", roleReason: "azure_cli_timeout" },
  { subscriptionId: SUB_C, displayName: "example-sandbox", state: "Enabled", selectable: true, unavailableReason: null, role: "Contributor", roleLevel: "contributor", roleScope: "resource-group", roleStatus: "measured", roleReason: null },
  { subscriptionId: SUB_D, displayName: "example-retired", state: "Disabled", selectable: false, unavailableReason: "subscription_not_enabled", role: null, roleLevel: null, roleStatus: "not-measured", roleReason: "subscription_not_enabled" },
  { subscriptionId: SUB_E, displayName: "example-audit", state: "Enabled", selectable: true, unavailableReason: null, role: "Reader", roleLevel: "reader", roleStatus: "measured", roleReason: null, readOnlyObservation: true, remediationCapability: "read-only" },
];
// Readiness domains come from the Rust handler, so a new domain is covered without editing this file. Statuses cycle through every state the card can render.
const READINESS = (() => {
  const source = fs.readFileSync(path.join(ROOT, "src/domains/settings/part10_discovery_readiness.rs"), "utf8");
  const statuses = ["ready", "partial", "degraded", "not_configured"];
  const domains = Array.from(source.matchAll(/"domain": "([^"]+)",\s*"label": "([^"]+)",\s*"labelKo": "([^"]+)"/g)).map(([, domain, label, labelKo], index) => {
    const status = statuses[index % statuses.length];
    return { domain, label, labelKo, status, reasonCode: status === "ready" ? null : "collector_not_yet_observed", requiredRole: "Reader", adminHandoffCli: "az example --scope <SUBSCRIPTION_ID>" };
  });
  return { overallStatus: "degraded", domains, privateAksClusters: [{ neutralId: "aks-example", name: "aks-example" }] };
})();
const GROUPS_A = ["rg-app", "rg-data", "rg-network", "rg-shared"].map((name) => ({ name, location: "koreacentral" }));

function expand(file, base, depth) {
  if (depth > 8) throw new Error("include depth exceeded: " + file);
  return fs
    .readFileSync(file, "utf8")
    .split("\n")
    .map((line) => {
      const m = line.trim().match(/^(?:<!-- @include:\s*(\S+)\s*-->|\/\* @include:\s*(\S+)\s*\*\/)$/);
      return m ? expand(path.join(base, m[1] || m[2]), base, depth + 1) : line;
    })
    .join("\n");
}

function startServer() {
  const page = expand(path.join(ROOT, "templates/settings.html"), path.join(ROOT, "templates"), 0);
  // The Console shell adds the deferred i18n engine to every page; `?i18n=1` mirrors that order.
  const shellTag = '<script defer src="/assets/fdai-console-shell.js"></script>';
  const pageI18n = page.replace(shellTag, shellTag + '\n  <script defer src="/assets/fdai-console-i18n.js"></script>');
  const server = http.createServer((req, res) => {
    const pathname = new URL(req.url, "http://harness").pathname;
    if (pathname.startsWith("/settings")) {
      res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
      return res.end(new URL(req.url, "http://harness").searchParams.has("i18n") ? pageI18n : page);
    }
    const asset = pathname.match(/^\/assets\/([a-z0-9-]+)\.(css|js)$/);
    if (asset) {
      const file = path.join(ROOT, "assets", asset[2], asset[1] + "." + asset[2]);
      if (fs.existsSync(file)) {
        res.writeHead(200, { "content-type": (asset[2] === "css" ? "text/css" : "application/javascript") + "; charset=utf-8" });
        return res.end(expand(file, path.join(ROOT, "assets"), 0));
      }
    }
    if (/\.(svg|png|woff2?|ico)$/.test(pathname)) {
      res.writeHead(200, { "content-type": "image/svg+xml" });
      return res.end('<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"/>');
    }
    res.writeHead(503, { "content-type": "application/json" });
    return res.end('{"error":"harness"}');
  });
  return new Promise((resolve) => server.listen(0, "127.0.0.1", () => resolve(server)));
}

function loadPlaywright() {
  for (const name of ["playwright", "/node_modules/playwright", path.join(ROOT, "..", "console", "node_modules", "playwright")]) {
    try {
      return require(name);
    } catch (_) {
      // try the next known location
    }
  }
  return null;
}

const failures = [];
let passed = 0;
function check(name, ok, detail) {
  if (ok) passed += 1;
  else failures.push(name + (detail === undefined ? "" : " :: " + JSON.stringify(detail)));
}

const json = (route, status, body) => route.fulfill({ status, contentType: "application/json", body: JSON.stringify(body) });
const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

// Fixture model: `saved` is what GET returns, `fx` tunes listing behavior per scenario.
async function openPage(browser, origin, viewport, fx) {
  const context = await browser.newContext({ viewport, reducedMotion: fx.reduced ? "reduce" : "no-preference" });
  const page = await context.newPage();
  const seen = { puts: [], deletes: [], rgCalls: {}, readinessCalls: 0, errors: [], shellErrors: [] };
  // The shared shell's `pagehide` handler reads an undeclared `w8RelTimeIntervalId`
  // (assets/js/shell/10-tail.js). It fires on reload/teardown only, is unrelated to this
  // feature and is owned by the shell, so it is recorded separately instead of hidden.
  page.on("pageerror", (error) => {
    const message = String(error.message);
    (message === "w8RelTimeIntervalId is not defined" ? seen.shellErrors : seen.errors).push(message);
  });
  await page.route(
    (url) => url.pathname.startsWith("/api/"),
    async (route) => {
      const request = route.request();
      const url = new URL(request.url());
      if (url.pathname === "/api/v1/settings/azure-scope" && request.method() === "GET") {
        const scopes = fx.saved || [];
        return json(route, 200, { source: scopes.length ? "state_kv" : "unconfigured", measurement_status: fx.savedStatus || "measured", connected: scopes.length > 0, scopes, auto_include: fx.autoInclude === true, writes_enabled: true, execution_authority: false });
      }
      if (url.pathname === "/api/v1/settings/azure-scope" && request.method() === "PUT") {
        const body = JSON.parse(request.postData() || "{}");
        seen.puts.push({ body, key: request.headers()["idempotency-key"] || "" });
        if (fx.refuse) return json(route, fx.refuse.status, { error: fx.refuse.error, reason: fx.refuse.reason, domain: "settings", persisted: false });
        if (fx.put === "disabled") return json(route, 200, { source: "local-validator", validated: true, persisted: false, connected: false, scopes: body.scopes });
        if (fx.put === "fail") return json(route, 503, { error: "settings_persistence_failed", reason: "db_unconfigured", persisted: false });
        return json(route, 200, { source: "state_kv", validated: true, persisted: true, connected: true, scopes: body.scopes, auto_include: body.autoInclude });
      }
      if (url.pathname === "/api/v1/settings/azure-scope" && request.method() === "DELETE") {
        seen.deletes.push({ key: request.headers()["idempotency-key"] || "" });
        if (fx.refuse) return json(route, fx.refuse.status, { error: fx.refuse.error, reason: fx.refuse.reason, domain: "settings", persisted: false });
        if (fx.del === "disabled") return json(route, 200, { source: "local-validator", disconnected: false, persisted: false, connected: false, scopes: [] });
        if (fx.del === "fail") return json(route, 503, { error: "settings_persistence_failed", reason: "db_unconfigured", persisted: false });
        fx.saved = [];
        return json(route, 200, { source: "state_kv", disconnected: true, persisted: true, connected: false, scopes: [] });
      }
      if (url.pathname === "/api/v1/settings/azure-scope/subscriptions") {
        if (fx.subDelay) await wait(fx.subDelay);
        if (fx.subs === "fail") return json(route, 503, { measurement_status: "not-measured", error: "azure_listing_unavailable", reason: "azure_cli_unavailable" });
        return json(route, 200, { source: "azure-cli", measurement_status: "measured", role_measurement_status: "partial", total: SUBSCRIPTIONS.length + (fx.extraSubs || []).length, subscriptions: SUBSCRIPTIONS.concat(fx.extraSubs || []) });
      }
      if (url.pathname === "/api/v1/settings/azure-scope/resource-groups") {
        const sub = url.searchParams.get("subscription_id");
        seen.rgCalls[sub] = (seen.rgCalls[sub] || 0) + 1;
        if (fx.rgDelay) await wait(fx.rgDelay);
        if (sub === SUB_B && seen.rgCalls[sub] === 1) return json(route, 503, { measurement_status: "not-measured", error: "azure_listing_unavailable", reason: "azure_cli_timeout" });
        const groups = sub === SUB_A ? GROUPS_A : [];
        return json(route, 200, { source: "azure-cli", measurement_status: "measured", subscriptionId: sub, total: groups.length, resourceGroups: groups });
      }
      if (url.pathname === "/api/v1/settings/discovery-readiness" && fx.readiness) {
        seen.readinessCalls += 1;
        return json(route, 200, fx.readiness);
      }
      return json(route, 503, { error: "harness" });
    }
  );
  await page.goto(origin + "/settings/scope" + (fx.i18n ? "?i18n=1" : ""), { waitUntil: "load" });
  if (fx.theme === "dark") await page.evaluate(() => document.documentElement.setAttribute("data-theme", "dark"));
  if (fx.reduced) await page.evaluate(() => document.documentElement.setAttribute("data-reduced-motion", "true"));
  await page.waitForFunction(() => document.getElementById("slAzScopeCard")?.getAttribute("data-az-scope-state") !== "loading");
  return { context, page, seen };
}

async function shot(page, name, selector) {
  if (!SHOTS) return;
  fs.mkdirSync(SHOTS, { recursive: true });
  await wait(450);
  const target = selector ? page.locator(selector) : page;
  await target.screenshot({ path: path.join(SHOTS, name + ".png") });
}

// Measures the settled layout: the step entrance animation briefly shifts content sideways.
const overflow = (page) =>
  page.evaluate(async () => {
    const entering = document.getAnimations().filter((a) => a.effect?.getComputedTiming().endTime !== Infinity);
    await Promise.allSettled(entering.map((a) => a.finished));
    const dialog = document.getElementById("slAzScopeDialog");
    const body = document.getElementById("slAzScopeBody");
    const rect = dialog.getBoundingClientRect();
    return {
      doc: document.documentElement.scrollWidth - document.documentElement.clientWidth,
      body: body.scrollWidth - body.clientWidth,
      inViewport: rect.left >= 0 && rect.right <= window.innerWidth + 0.5 && rect.top >= 0 && rect.bottom <= window.innerHeight + 0.5,
    };
  });

const text = (page, selector) => page.locator(selector).first().innerText();
const subCard = (id) => `#slAzScopeCards .az-scope-sub-card[data-az-sub="${id}"]`;
const subRow = (id) => `#slAzScopeSubList .az-scope-sub-row:has([data-az-sub-check="${id}"])`;
const pickMode = (page, id, mode) => page.locator(`${subCard(id)} input[type=radio][value="${mode}"]`).check({ force: true });

async function desktopFlow(browser, origin) {
  const { context, page, seen } = await openPage(browser, origin, { width: 1440, height: 900 }, { rgDelay: 700 });
  check("route shows the onboarding section", await page.locator("#slAzScopeCard").isVisible());
  check("card starts not connected", (await text(page, "#slAzScopeBadgeText")) === "미연결", await text(page, "#slAzScopeBadgeText"));
  check("details hidden while not connected", await page.locator("#slAzScopeDetailsWrap").isHidden());
  await shot(page, "01-card-not-connected-1440", "#slAzScopeCard");

  await page.click("#slAzScopeOpenBtn");
  await page.waitForSelector("#slAzScopeSubList .az-scope-sub-row");
  check("dialog is a labelled modal", await page.evaluate(() => {
    const d = document.getElementById("slAzScopeDialog");
    return d.getAttribute("role") === "dialog" && d.getAttribute("aria-modal") === "true" && !!document.getElementById(d.getAttribute("aria-labelledby"));
  }));
  check("focus moves to the subscription search", await page.evaluate(() => document.activeElement?.id === "slAzScopeSubSearch"));
  check("five subscriptions listed", (await page.locator("#slAzScopeSubList .az-scope-sub-row").count()) === 5);
  check("next blocked with no subscription", await page.locator("#slAzScopeNextBtn").isDisabled());
  check("disabled subscription cannot be selected", await page.locator(`[data-az-sub-check="${SUB_D}"]`).isDisabled());
  check("disabled subscription states its reason", (await text(page, "#slAzScopeSubList .az-scope-sub-row.is-disabled .az-scope-reason")).includes("선택할 수 없음"));
  check("unmeasured role is reported as not measured", (await text(page, `${subRow(SUB_B)} .az-scope-role`)) === "역할 미확인" && (await page.getAttribute(`${subRow(SUB_B)} .az-scope-role`, "data-az-role")) === "unknown");
  check("unmeasured role stays selectable", await page.locator(`[data-az-sub-check="${SUB_B}"]`).isEnabled());

  await page.fill("#slAzScopeSubSearch", "sandbox");
  check("search narrows by name", (await page.locator("#slAzScopeSubList .az-scope-sub-row").count()) === 1);
  await page.fill("#slAzScopeSubSearch", "no-such-subscription");
  check("search shows an empty state", (await page.locator('#slAzScopeSubList [data-az-state="empty"]').count()) === 1);
  await page.fill("#slAzScopeSubSearch", "");
  await page.check(`[data-az-sub-check="${SUB_A}"]`);
  await page.check(`[data-az-sub-check="${SUB_B}"]`);
  check("selected count updates", (await text(page, "#slAzScopeSubCount")) === "2개 선택됨", await text(page, "#slAzScopeSubCount"));
  check("next enabled after selection", await page.locator("#slAzScopeNextBtn").isEnabled());
  await shot(page, "02-step1-subscriptions-1440");

  await page.click("#slAzScopeNextBtn");
  await page.waitForSelector(subCard(SUB_A));
  check("step indicator marks step 2", (await page.getAttribute('#slAzScopeSteps [data-az-step-ind="2"]', "aria-current")) === "step");
  check("one scope section per subscription", (await page.locator("#slAzScopeCards .az-scope-sub-card").count()) === 2);
  check("default mode is whole subscription", (await page.getAttribute(`${subCard(SUB_A)} .az-scope-toggle`, "data-mode")) === "all");
  check("toggle is a radiogroup", (await page.getAttribute(`${subCard(SUB_A)} .az-scope-toggle`, "role")) === "radiogroup");
  check("no resource-group read before the toggle", Object.keys(seen.rgCalls).length === 0, seen.rgCalls);
  check("bulk button shown for several subscriptions", await page.locator("#slAzScopeAllBtn").isVisible());

  const thumbBefore = await page.evaluate((sel) => document.querySelector(sel).getBoundingClientRect().left, `${subCard(SUB_A)} .az-scope-toggle-thumb`);
  await pickMode(page, SUB_A, "resourceGroups");
  await page.waitForSelector(`${subCard(SUB_A)} [role="status"][aria-busy="true"]`);
  check("loading skeleton hides its decoration", (await page.locator(`${subCard(SUB_A)} [role="status"] [aria-hidden="true"] .cs-skeleton`).count()) > 0);
  await shot(page, "03-step2-loading-1440");
  await page.waitForSelector(`${subCard(SUB_A)} .az-scope-rg-row`);
  const thumbAfter = await page.evaluate((sel) => document.querySelector(sel).getBoundingClientRect().left, `${subCard(SUB_A)} .az-scope-toggle-thumb`);
  check("toggle thumb slides to the chosen option", thumbAfter - thumbBefore > 40, { thumbBefore, thumbAfter });
  check("resource groups listed after load", (await page.locator(`${subCard(SUB_A)} .az-scope-rg-row`).count()) === 4);
  check("zero selected blocks next", await page.locator("#slAzScopeNextBtn").isDisabled());
  check("inline validation is visible", await page.locator(`${subCard(SUB_A)} .az-scope-inline-error`).isVisible());
  check("footer explains the block", (await text(page, "#slAzScopeFootHint")).includes("1개"));
  await shot(page, "04-step2-validation-1440");

  await page.check(`${subCard(SUB_A)} [data-az-rg-check="rg-app"]`);
  await page.check(`${subCard(SUB_A)} [data-az-rg-check="rg-data"]`);
  check("header count follows the selection", (await text(page, `${subCard(SUB_A)} .az-scope-count`)) === "2개 선택됨");
  check("validation clears after selection", await page.locator(`${subCard(SUB_A)} .az-scope-inline-error`).isHidden());
  await page.fill(`${subCard(SUB_A)} input[type=search]`, "net");
  check("resource-group search narrows", (await page.locator(`${subCard(SUB_A)} .az-scope-rg-row`).count()) === 1);
  await page.fill(`${subCard(SUB_A)} input[type=search]`, "");

  await pickMode(page, SUB_B, "resourceGroups");
  await page.waitForSelector(`${subCard(SUB_B)} [data-az-state="error"]`);
  check("listing failure is an alert with retry", (await page.locator(`${subCard(SUB_B)} [role="alert"] [data-az-action="retry-resource-groups"]`).count()) === 1);
  check("failed listing still blocks next", await page.locator("#slAzScopeNextBtn").isDisabled());
  await shot(page, "05-step2-error-1440");
  await page.click(`${subCard(SUB_B)} [data-az-action="retry-resource-groups"]`);
  await page.waitForSelector(`${subCard(SUB_B)} [data-az-state="empty"]`);
  check("retry re-reads the listing", seen.rgCalls[SUB_B] === 2, seen.rgCalls);
  check("empty subscription offers whole-subscription", (await page.locator(`${subCard(SUB_B)} [data-az-action="switch-to-all"]`).count()) === 1);
  await shot(page, "06-step2-empty-1440");
  await page.click(`${subCard(SUB_B)} [data-az-action="switch-to-all"]`);
  check("empty state returns to whole subscription", (await page.getAttribute(`${subCard(SUB_B)} .az-scope-toggle`, "data-mode")) === "all");
  check("next enabled once every section is valid", await page.locator("#slAzScopeNextBtn").isEnabled());
  check("step 2 has no horizontal overflow", await overflow(page).then((o) => o.doc <= 0 && o.body <= 0 && o.inViewport), await overflow(page));
  await shot(page, "07-step2-selected-1440");

  await page.click("#slAzScopeNextBtn");
  await page.waitForSelector("#slAzScopeReview .az-scope-review-item");
  check("review lists each subscription", (await page.locator("#slAzScopeReview .az-scope-review-item").count()) === 2);
  check("review total summarizes the scope", (await text(page, "#slAzScopeReviewTotal")) === "구독 2개 · 구독 전체 1개 · 리소스 그룹 2개", await text(page, "#slAzScopeReviewTotal"));
  await shot(page, "08-step3-review-1440");
  await page.click("#slAzScopeBackBtn");
  check("back keeps the draft", (await text(page, `${subCard(SUB_A)} .az-scope-count`)) === "2개 선택됨");
  await page.click("#slAzScopeNextBtn");
  await page.click("#slAzScopeNextBtn");
  await page.waitForSelector("#slAzScopeResult:not([hidden])");
  check("one save request", seen.puts.length === 1, seen.puts.length);
  check("saved model keeps the agreed shape", JSON.stringify(seen.puts[0]?.body) === JSON.stringify({ scopes: [
    { subscriptionId: SUB_A, mode: "resourceGroups", resourceGroups: ["rg-app", "rg-data"] },
    { subscriptionId: SUB_B, mode: "all", resourceGroups: [] },
  ], autoInclude: false }), seen.puts[0]?.body);
  check("save carries an idempotency key", (seen.puts[0]?.key || "").startsWith("az-scope-"));
  check("save result is announced", (await page.locator("#slAzScopeLive").textContent()).includes("저장했습니다"));
  await shot(page, "09-step3-saved-1440");
  await page.click("#slAzScopeNextBtn");
  check("done closes the dialog", await page.locator("#slAzScopeModal").isHidden());
  check("focus returns to the opener", await page.evaluate(() => document.activeElement?.id === "slAzScopeOpenBtn"));
  check("card shows connected", (await text(page, "#slAzScopeBadgeText")) === "연결됨");
  check("card summary matches", (await text(page, "#slAzScopeSummary")) === "구독 2개 · 구독 전체 1개 · 리소스 그룹 2개", await text(page, "#slAzScopeSummary"));
  await page.click("#slAzScopeDetailsBtn");
  check("details disclosure expands", (await page.getAttribute("#slAzScopeDetailsBtn", "aria-expanded")) === "true" && (await page.locator("#slAzScopeDetails .az-scope-detail-item").count()) === 2);
  // Regression guard: toggling details across viewport heights must not shift page width or x-position
  await page.setViewportSize({ width: 1920, height: 1080 });
  await page.click("#slAzScopeDetailsBtn");
  const collapsedRect = await page.evaluate(() => {
    const r = document.getElementById("slAzScopeCard").getBoundingClientRect();
    return { x: Math.round(r.x * 10) / 10, w: Math.round(r.width * 10) / 10 };
  });
  await page.click("#slAzScopeDetailsBtn");
  const expandedRect = await page.evaluate(() => {
    const r = document.getElementById("slAzScopeCard").getBoundingClientRect();
    return { x: Math.round(r.x * 10) / 10, w: Math.round(r.width * 10) / 10 };
  });
  check("expanding details causes zero horizontal shift", collapsedRect.x === expandedRect.x && collapsedRect.w === expandedRect.w, { collapsedRect, expandedRect });
  await page.setViewportSize({ width: 1440, height: 900 });
  await shot(page, "10-card-connected-details-1440", "#slAzScopeCard");
  check("no page errors in the desktop flow", seen.errors.length === 0, seen.errors);
  await context.close();
}

// A subscription FDAI cannot read is listed with guidance, and new subscriptions can be included.
async function automaticScope(browser, origin) {
  const locked = { subscriptionId: SUB_F, displayName: "example-restricted", state: "Enabled", selectable: false, unavailableReason: "no_role_assignment", role: null, roleLevel: "none", roleStatus: "measured", roleReason: null };
  const saved = [{ subscriptionId: SUB_A, mode: "all", resourceGroups: [] }];
  const { context, page, seen } = await openPage(browser, origin, { width: 1440, height: 900 }, { saved, autoInclude: true, extraSubs: [locked] });
  check("card states automatic observation", (await text(page, "#slAzScopeSummary")).endsWith("모든 구독을 자동으로 관제"), await text(page, "#slAzScopeSummary"));
  await page.click("#slAzScopeOpenBtn");
  await page.waitForSelector(subRow(SUB_F));
  check("unreadable subscription says permission needed", (await text(page, `${subRow(SUB_F)} .az-scope-cell-state`)).includes("권한 필요"));
  check("unreadable subscription explains how to grant it", (await text(page, `${subRow(SUB_F)} .az-scope-reason`)).includes("Reader"));
  check("unreadable subscription cannot be selected", await page.locator(`[data-az-sub-check="${SUB_F}"]`).isDisabled());
  check("automatic option is prefilled", await page.locator("#slAzScopeAuto").isChecked());
  check("step 1 fits with the automatic option", await overflow(page).then((o) => o.doc <= 0 && o.body <= 0 && o.inViewport), await overflow(page));
  await page.locator("#slAzScopeAuto").scrollIntoViewIfNeeded();
  await shot(page, "17-step1-automatic-1440");
  await page.uncheck("#slAzScopeAuto");
  await page.click("#slAzScopeCancelBtn");
  await page.click("#slAzScopeOpenBtn");
  check("cancel discards the automatic choice", await page.locator("#slAzScopeAuto").isChecked());
  await page.uncheck("#slAzScopeAuto");
  for (let i = 0; i < 3; i += 1) await page.click("#slAzScopeNextBtn");
  await page.waitForSelector("#slAzScopeResult:not([hidden])");
  check("turning automatic off is saved", seen.puts.length === 1 && seen.puts[0].body.autoInclude === false, seen.puts);
  check("card drops the automatic note", !(await page.locator("#slAzScopeSummary").textContent()).includes("자동"));
  check("no page errors in the automatic flow", seen.errors.length === 0, seen.errors);
  await context.close();
}

async function savedAndKeyboard(browser, origin) {
  const saved = [{ subscriptionId: SUB_A, mode: "resourceGroups", resourceGroups: ["rg-app", "rg-removed"] }, { subscriptionId: SUB_C, mode: "all", resourceGroups: [] }];
  const { context, page, seen } = await openPage(browser, origin, { width: 993, height: 641 }, { saved, put: "disabled", theme: "dark" });
  check("saved scope renders connected", (await text(page, "#slAzScopeBadgeText")) === "연결됨");
  await page.click("#slAzScopeDetailsBtn");
  await page.waitForSelector('#slAzScopeDetails [data-az-missing="true"]');
  check("deleted resource group is marked not found", (await text(page, '#slAzScopeDetails [data-az-missing="true"]')).includes("찾을 수 없음"));
  check("existing resource group is not flagged", (await page.locator('#slAzScopeDetails [data-az-missing="true"]').count()) === 1);
  await shot(page, "11-card-missing-group-dark-993", "#slAzScopeCard");

  await page.click("#slAzScopeOpenBtn");
  await page.waitForSelector("#slAzScopeSubList .az-scope-sub-row");
  check("draft is prefilled from the saved scope", (await text(page, "#slAzScopeSubCount")) === "2개 선택됨");
  for (let i = 0; i < 24; i += 1) await page.keyboard.press("Tab");
  check("tab focus stays inside the dialog", await page.evaluate(() => document.getElementById("slAzScopeDialog").contains(document.activeElement)));
  await page.keyboard.press("Escape");
  check("escape closes the dialog", await page.locator("#slAzScopeModal").isHidden());
  check("escape returns focus to the opener", await page.evaluate(() => document.activeElement?.id === "slAzScopeOpenBtn"));

  await page.click("#slAzScopeOpenBtn");
  await page.click("#slAzScopeNextBtn");
  await page.waitForSelector(`${subCard(SUB_A)} .az-scope-rg-row`);
  check("saved but deleted group stays visible in the editor", (await page.locator(`${subCard(SUB_A)} .az-scope-rg-row .is-missing`).count()) === 1);
  check("step 2 fits at 993x641", await overflow(page).then((o) => o.doc <= 0 && o.body <= 0 && o.inViewport), await overflow(page));
  await shot(page, "12-step2-dark-993");
  await page.click("#slAzScopeAllBtn");
  check("bulk button sets every subscription to whole", await page.evaluate(() => Array.from(document.querySelectorAll("#slAzScopeCards .az-scope-toggle")).every((n) => n.getAttribute("data-mode") === "all")));
  await page.click("#slAzScopeNextBtn");
  await page.click("#slAzScopeNextBtn");
  await page.waitForSelector('#slAzScopeResult[data-tone="warn"]');
  check("unsaved validation is stated honestly", (await text(page, "#slAzScopeResultText")).includes("저장되지 않았습니다"));
  await page.click("#slAzScopeNextBtn");
  check("card keeps the previously saved scope", (await text(page, "#slAzScopeSummary")) === "구독 2개 · 구독 전체 1개 · 리소스 그룹 2개", await text(page, "#slAzScopeSummary"));
  check("no page errors in the saved flow", seen.errors.length === 0, seen.errors);
  await context.close();
}

async function mobileAndFailures(browser, origin) {
  const { context, page, seen } = await openPage(browser, origin, { width: 390, height: 844 }, { reduced: true, put: "fail" });
  check("page has no horizontal overflow at 390", await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth));
  await shot(page, "13-card-390", "#slAzScopeCard");
  await page.click("#slAzScopeOpenBtn");
  await page.waitForSelector("#slAzScopeSubList .az-scope-sub-row");
  check("no running animation under reduced motion", await page.evaluate(() => document.getAnimations().filter((a) => a.playState === "running" && document.getElementById("slAzScopeModal").contains(a.effect?.target)).length === 0));
  check("step 1 fits at 390x844", await overflow(page).then((o) => o.doc <= 0 && o.body <= 0 && o.inViewport), await overflow(page));
  await shot(page, "14-step1-390");
  await page.check(`[data-az-sub-check="${SUB_A}"]`);
  await page.click("#slAzScopeNextBtn");
  check("single subscription keeps the same toggle", (await page.locator(`${subCard(SUB_A)} .az-scope-toggle input[type=radio]`).count()) === 2);
  check("bulk button hidden for one subscription", await page.locator("#slAzScopeAllBtn").isHidden());
  await pickMode(page, SUB_A, "resourceGroups");
  await page.waitForSelector(`${subCard(SUB_A)} .az-scope-rg-row`);
  await page.check(`${subCard(SUB_A)} [data-az-rg-check="rg-shared"]`);
  const targets = await page.evaluate(() => {
    const h = (sel) => Math.round(document.querySelector(sel).getBoundingClientRect().height);
    return { option: h(".az-scope-toggle-option"), row: h(".az-scope-rg-row"), next: h("#slAzScopeNextBtn"), close: h("#slAzScopeCloseBtn") };
  });
  check("mobile touch targets are at least 44px", Object.values(targets).every((v) => v >= 44), targets);
  check("step 2 fits at 390x844", await overflow(page).then((o) => o.doc <= 0 && o.body <= 0 && o.inViewport), await overflow(page));
  await shot(page, "15-step2-390");
  await page.click("#slAzScopeNextBtn");
  await page.click("#slAzScopeNextBtn");
  await page.waitForSelector('#slAzScopeResult[data-tone="error"]');
  check("save failure keeps the dialog and allows retry", (await page.locator("#slAzScopeModal").isVisible()) && (await page.locator("#slAzScopeNextBtn").isEnabled()) && (await text(page, "#slAzScopeNextBtn")) === "범위 저장");
  check("failed save leaves the card not connected", (await page.locator("#slAzScopeBadgeText").textContent()) === "미연결");
  await shot(page, "16-step3-save-failed-390");
  check("no page errors in the mobile flow", seen.errors.length === 0, seen.errors);
  await context.close();

  const failed = await openPage(browser, origin, { width: 1440, height: 900 }, { subs: "fail", savedStatus: "not-measured" });
  check("unmeasured store is not shown as zero", (await text(failed.page, "#slAzScopeBadgeText")) === "미측정" && (await failed.page.locator("#slAzScopeNote").isVisible()));
  await failed.page.click("#slAzScopeOpenBtn");
  await failed.page.waitForSelector('#slAzScopeSubList [data-az-state="error"]');
  check("subscription failure shows no sample rows", (await failed.page.locator("#slAzScopeSubList .az-scope-sub-row").count()) === 0 && (await failed.page.locator('#slAzScopeSubList [data-az-action="retry-subscriptions"]').count()) === 1);
  await shot(failed.page, "17-step1-unavailable-1440");
  await failed.context.close();
}

// Sign-in and role refusals answer with `error` and no `reason`; storage and validation refusals
// carry `reason`. Each must name its cause in both languages, for a save and for a disconnect.
async function refusedChanges(browser, origin) {
  const refusals = [
    { status: 503, error: "operator_authenticator_unconfigured", ko: "로그인 설정이 없어", en: "Sign-in is not set up" },
    { status: 401, error: "operator_authentication_required", ko: "로그인을 확인하지 못했습니다", en: "Your sign-in could not be confirmed" },
    { status: 403, error: "insufficient_operator_role", ko: "승인자 또는 소유자 역할", en: "Approver or Owner role" },
    { status: 403, error: "cross_origin_mutation_denied", ko: "다른 주소에서 보낸 요청", en: "came from another address" },
    { status: 500, error: "unlisted_refusal", ko: "(unlisted_refusal)", en: "(unlisted_refusal)" },
    { status: 503, error: "settings_persistence_failed", reason: "pg_mutation_timeout", ko: "저장되었는지 알 수 없습니다", en: "unknown whether the change was stored", absent: /저장하지 못했습니다|해제하지 못했습니다|Not saved|Not disconnected/ },
    { status: 503, error: "settings_persistence_failed", reason: "database_write_failed", ko: "변경을 저장하지 못했습니다", en: "could not save the change" },
    { status: 400, error: "invalid_azure_scope", reason: "too_many_resource_groups", ko: "선택한 항목이 너무 많습니다", en: "Too many items are selected" },
    { status: 400, error: "invalid_azure_scope", reason: "invalid_subscription_id", ko: "형식이 올바르지 않습니다", en: "has an invalid format" },
    { status: 400, error: "invalid_azure_scope", reason: "duplicate_resource_group", ko: "두 번 선택되었습니다", en: "was selected twice" },
  ];
  const fx = { saved: [{ subscriptionId: SUB_A, mode: "all", resourceGroups: [] }], reduced: true, i18n: true };
  const { context, page, seen } = await openPage(browser, origin, { width: 390, height: 844 }, fx);
  const expectCopy = async (what, selector, refusal) => {
    for (const lang of ["en", "ko"]) {
      await setLang(page, lang);
      const shown = await text(page, selector);
      check(`${what} refused by ${refusal.reason || refusal.error} names the cause (${lang})`, shown.includes(refusal[lang]) && !refusal.absent?.test(shown), shown);
    }
  };

  await setLang(page, "ko");
  await page.click("#slAzScopeDisconnectBtn");
  for (const refusal of refusals) {
    fx.refuse = refusal;
    const before = seen.deletes.length;
    await page.click("#slAzScopeDisconnectConfirmBtn");
    await page.waitForFunction((ko) => document.getElementById("slAzScopeDisconnectStatus").textContent.includes(ko), refusal.ko, { timeout: 5000 }).catch(() => {});
    check(`disconnect sent once for ${refusal.reason || refusal.error}`, seen.deletes.length === before + 1);
    await expectCopy("disconnect", "#slAzScopeDisconnectStatus", refusal);
  }

  await page.click("#slAzScopeOpenBtn");
  await page.waitForSelector("#slAzScopeSubList .az-scope-sub-row");
  await page.click("#slAzScopeNextBtn");
  await page.click("#slAzScopeNextBtn");
  for (const refusal of refusals) {
    fx.refuse = refusal;
    const before = seen.puts.length;
    await page.click("#slAzScopeNextBtn");
    await page.waitForFunction((ko) => document.getElementById("slAzScopeResultText")?.textContent.includes(ko), refusal.ko, { timeout: 5000 }).catch(() => {});
    check(`save sent once for ${refusal.reason || refusal.error}`, seen.puts.length === before + 1);
    await expectCopy("save", "#slAzScopeResultText", refusal);
    if (refusal === refusals[0]) {
      check("refused save fits at 390x844", await overflow(page).then((o) => o.doc <= 0 && o.body <= 0 && o.inViewport), await overflow(page));
      await shot(page, "25-save-refused-390");
    }
  }
  check("refused save keeps the dialog and allows retry", (await page.locator("#slAzScopeModal").isVisible()) && (await page.locator("#slAzScopeNextBtn").isEnabled()));
  check("no page errors in the refusal flow", seen.errors.length === 0, seen.errors);
  await context.close();
}

const HANGUL = /[\uac00-\ud7a3]/;
const COPY = {
  ko: { title: "Azure 범위", connected: "연결됨", notConnected: "미연결", disconnect: "연결 해제", confirm: "연결 해제 확인", edit: "범위 편집", set: "범위 설정", dialog: "Azure 범위 설정", search: "구독 이름 또는 ID 검색", close: "Azure 범위 설정 닫기", colRole: "역할", unknown: "역할 미확인", readOnly: "관찰 전용(Reader)", notEnabled: "사용 가능이 아닙니다", done: "연결을 해제했습니다", unsaved: "연결이 해제되지 않았습니다", failed: "연결을 해제하지 못했습니다" },
  en: { title: "Azure scope", connected: "Connected", notConnected: "Not connected", disconnect: "Disconnect", confirm: "Confirm disconnect", edit: "Edit scope", set: "Set scope", dialog: "Set Azure scope", search: "Search by subscription name or ID", close: "Close Azure scope setup", colRole: "Role", unknown: "Role not measured", readOnly: "Read-only observation (Reader)", notEnabled: "not enabled", done: "is disconnected", unsaved: "Not disconnected. Settings writes are disabled", failed: "Not disconnected." },
};

async function setLang(page, lang) {
  await page.evaluate((next) => window.fdaiV1I18n.setLang(next), lang);
  await wait(120);
}

// Role badges, insufficient-permission rows, disconnect and ko/en switching, at one viewport,
// theme and language. `full` adds the cancel, round-trip and failure branches once.
async function rolesDisconnectVariant(browser, origin, viewport, theme, lang, full) {
  const tag = `${viewport.width}-${theme}-${lang}`;
  const c = COPY[lang];
  const saved = [{ subscriptionId: SUB_A, mode: "all", resourceGroups: [] }, { subscriptionId: SUB_C, mode: "resourceGroups", resourceGroups: ["rg-app"] }];
  const { context, page, seen } = await openPage(browser, origin, viewport, { saved, theme, i18n: true });
  check(`[${tag}] i18n engine is loaded`, await page.evaluate(() => typeof window.fdaiV1I18n?.setLang === "function"));
  await setLang(page, lang);
  const cardTitle = ((await page.locator("#slAzScopeTitle").textContent()) || "").trim();
  check(`[${tag}] card title follows the language`, cardTitle === c.title, cardTitle);
  check(`[${tag}] card shows connected`, (await text(page, "#slAzScopeBadgeText")) === c.connected);
  check(`[${tag}] disconnect button is offered while connected`, (await page.locator("#slAzScopeDisconnectBtn").isVisible()) && (await text(page, "#slAzScopeDisconnectBtn")) === c.disconnect);
  check(`[${tag}] edit button follows the language`, (await text(page, "#slAzScopeOpenBtn")) === c.edit);
  check(`[${tag}] every keyed node resolves`, await page.evaluate(() => {
    const keys = new Set(window.fdaiSettingsAzureScope.staticKeys());
    const nodes = Array.from(document.querySelectorAll("#slAzScopeCard [data-i18n], #slAzScopeModal [data-i18n], #slAzScopeCard [data-i18n-aria-label], #slAzScopeModal [data-i18n-aria-label], #slAzScopeModal [data-i18n-placeholder]"));
    return nodes.length >= 25 && nodes.every((n) => ["data-i18n", "data-i18n-aria-label", "data-i18n-placeholder"].every((a) => !n.hasAttribute(a) || keys.has(n.getAttribute(a))));
  }));
  if (lang === "en") check(`[${tag}] card has no Korean left`, !HANGUL.test(await text(page, "#slAzScopeCard")), await text(page, "#slAzScopeCard"));
  await shot(page, `20-card-connected-${tag}`, "#slAzScopeCard");

  await page.click("#slAzScopeOpenBtn");
  await page.waitForSelector("#slAzScopeSubList .az-scope-sub-row");
  check(`[${tag}] dialog title follows the language`, (await text(page, "#slAzScopeModalTitle")) === c.dialog);
  check(`[${tag}] search placeholder follows the language`, (await page.getAttribute("#slAzScopeSubSearch", "placeholder")) === c.search);
  check(`[${tag}] close label follows the language`, (await page.getAttribute("#slAzScopeCloseBtn", "aria-label")) === c.close);
  check(`[${tag}] owner role badge`, (await text(page, `${subRow(SUB_A)} .az-scope-role`)) === "Owner" && (await page.getAttribute(`${subRow(SUB_A)} .az-scope-role`, "data-az-role")) === "owner");
  check(`[${tag}] contributor role badge`, (await text(page, `${subRow(SUB_C)} .az-scope-role.is-sufficient`)) === "Contributor");
  check(`[${tag}] unmeasured role is not shown as a role`, (await text(page, `${subRow(SUB_B)} .az-scope-role.is-unknown`)) === c.unknown);
  check(`[${tag}] reader role badge is selectable for observation`, (await text(page, `${subRow(SUB_E)} .az-scope-role.is-sufficient`)) === "Reader");
  check(`[${tag}] reader-only subscription can be selected for read-only observation`, await page.locator(`[data-az-sub-check="${SUB_E}"]`).isEnabled());
  check(`[${tag}] role granted on resource groups only is stated and selectable`, (await page.getAttribute(`${subRow(SUB_C)} .az-scope-reason`, "data-az-reason")) === "resource_group_role_only" && (await page.locator(`[data-az-sub-check="${SUB_C}"]`).isEnabled()));
  check(`[${tag}] reader-only subscription states its read-only observation note`, (await page.getAttribute(`${subRow(SUB_E)} .az-scope-reason`, "data-az-reason")) === "read_only_observation" && (await text(page, `${subRow(SUB_E)} .az-scope-reason`)).includes(c.readOnly), await text(page, `${subRow(SUB_E)} .az-scope-reason`));
  check(`[${tag}] disabled subscription states its reason`, (await page.locator(`[data-az-sub-check="${SUB_D}"]`).isDisabled()) && (await text(page, `${subRow(SUB_D)} .az-scope-reason`)).includes(c.notEnabled));
  await page.locator(`${subRow(SUB_D)}`).click({ force: true });
  check(`[${tag}] clicking a blocked row selects nothing`, !(await page.locator(`[data-az-sub-check="${SUB_D}"]`).isChecked()));
  if (lang === "en") check(`[${tag}] dialog has no Korean left`, !HANGUL.test(await text(page, "#slAzScopeDialog")), await text(page, "#slAzScopeDialog"));
  check(`[${tag}] role step fits the viewport`, await overflow(page).then((o) => o.doc <= 0 && o.body <= 0 && o.inViewport), await overflow(page));
  check(`[${tag}] role badges are not clipped`, await page.evaluate(() => Array.from(document.querySelectorAll("#slAzScopeSubList .az-scope-role")).every((n) => n.scrollWidth <= n.clientWidth + 1)));
  await shot(page, `21-step1-roles-${tag}`);
  if (full) {
    const other = lang === "en" ? "ko" : "en";
    await setLang(page, other);
    check(`[${tag}] open dialog re-renders on language change`, (await text(page, "#slAzScopeModalTitle")) === COPY[other].dialog && (await text(page, `${subRow(SUB_B)} .az-scope-role`)) === COPY[other].unknown && (await page.getAttribute("#slAzScopeSubSearch", "placeholder")) === COPY[other].search);
    await setLang(page, lang);
    check(`[${tag}] language round trip restores the text`, (await text(page, "#slAzScopeModalTitle")) === c.dialog && (await text(page, "#slAzScopePane1Title")) !== "");
  }
  await page.keyboard.press("Escape");

  await page.click("#slAzScopeDisconnectBtn");
  check(`[${tag}] disconnect asks for confirmation first`, (await page.locator("#slAzScopeDisconnectConfirm").isVisible()) && seen.deletes.length === 0 && (await page.getAttribute("#slAzScopeDisconnectBtn", "aria-expanded")) === "true");
  check(`[${tag}] confirmation copy follows the language`, (await text(page, "#slAzScopeDisconnectConfirmBtn")) === c.confirm && (lang === "ko" || !HANGUL.test(await text(page, "#slAzScopeDisconnectConfirm"))));
  check(`[${tag}] confirmation fits the page`, await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth));
  await wait(280);
  await shot(page, `22-disconnect-confirm-${tag}`, "#slAzScopeCard");
  if (full) {
    await page.click("#slAzScopeDisconnectCancelBtn");
    check(`[${tag}] cancel keeps the scope connected`, (await page.locator("#slAzScopeDisconnectConfirm").isHidden()) && seen.deletes.length === 0 && (await text(page, "#slAzScopeBadgeText")) === c.connected);
    check(`[${tag}] cancel returns focus to the disconnect button`, await page.evaluate(() => document.activeElement?.id === "slAzScopeDisconnectBtn"));
    await page.click("#slAzScopeDisconnectBtn");
  }
  await page.click("#slAzScopeDisconnectConfirmBtn");
  await page.waitForFunction(() => document.getElementById("slAzScopeCard")?.getAttribute("data-az-scope-state") === "disconnected");
  check(`[${tag}] one disconnect request with an idempotency key`, seen.deletes.length === 1 && seen.deletes[0].key.startsWith("az-scope-disconnect-"), seen.deletes);
  check(`[${tag}] card returns to not connected`, (await text(page, "#slAzScopeBadgeText")) === c.notConnected);
  check(`[${tag}] disconnect controls are withdrawn`, (await page.locator("#slAzScopeDisconnectBtn").isHidden()) && (await page.locator("#slAzScopeDisconnectConfirm").isHidden()) && (await page.locator("#slAzScopeDetailsWrap").isHidden()));
  check(`[${tag}] open button offers a new scope`, (await text(page, "#slAzScopeOpenBtn")) === c.set);
  check(`[${tag}] disconnect result is stated`, (await text(page, "#slAzScopeDisconnectStatus")).includes(c.done), await text(page, "#slAzScopeDisconnectStatus"));
  check(`[${tag}] focus moves to the scope button`, await page.evaluate(() => document.activeElement?.id === "slAzScopeOpenBtn"));
  if (lang === "en") check(`[${tag}] disconnected card has no Korean left`, !HANGUL.test(await text(page, "#slAzScopeCard")), await text(page, "#slAzScopeCard"));
  await shot(page, `23-after-disconnect-${tag}`, "#slAzScopeCard");
  if (full) {
    await page.reload({ waitUntil: "load" });
    await page.waitForFunction(() => document.getElementById("slAzScopeCard")?.getAttribute("data-az-scope-state") !== "loading");
    check(`[${tag}] reload still reads not connected`, (await page.locator("#slAzScopeDisconnectBtn").isHidden()) && (await page.getAttribute("#slAzScopeCard", "data-az-scope-state")) === "disconnected");
    await page.click("#slAzScopeOpenBtn");
    await page.waitForSelector("#slAzScopeSubList .az-scope-sub-row");
    check(`[${tag}] editor starts empty after disconnect`, await page.locator("#slAzScopeNextBtn").isDisabled());
    await page.keyboard.press("Escape");
  }
  check(`[${tag}] no page errors`, seen.errors.length === 0, seen.errors);
  await context.close();
}

async function rolesDisconnectAndLocale(browser, origin) {
  let first = true;
  for (const viewport of [{ width: 1440, height: 900 }, { width: 390, height: 844 }]) {
    for (const theme of ["light", "dark"]) {
      for (const lang of ["ko", "en"]) {
        await rolesDisconnectVariant(browser, origin, viewport, theme, lang, first || (viewport.width === 390 && theme === "light" && lang === "en"));
        first = false;
      }
    }
  }
  const saved = [{ subscriptionId: SUB_A, mode: "all", resourceGroups: [] }];
  for (const [del, tone, key] of [["disabled", "warn", "unsaved"], ["fail", "error", "failed"]]) {
    const { context, page, seen } = await openPage(browser, origin, { width: 1440, height: 900 }, { saved, del, i18n: true });
    await setLang(page, "ko");
    await page.click("#slAzScopeDisconnectBtn");
    await page.click("#slAzScopeDisconnectConfirmBtn");
    await page.waitForSelector(`#slAzScopeDisconnectStatus[data-tone="${tone}"]`);
    check(`disconnect ${del} is stated honestly`, (await text(page, "#slAzScopeDisconnectStatus")).includes(COPY.ko[key]), await text(page, "#slAzScopeDisconnectStatus"));
    check(`disconnect ${del} keeps the scope connected`, (await text(page, "#slAzScopeBadgeText")) === "연결됨" && (await page.locator("#slAzScopeDisconnectConfirmBtn").isEnabled()) && seen.deletes.length === 1);
    await shot(page, `24-disconnect-${del}-1440`, "#slAzScopeCard");
    await context.close();
  }
}

// Static markup of the two named panels, mounted as a detached copy in English: every static
// text node and attribute outside a `data-i18n-skip` owner must be translated by the Console
// catalogs. The copy keeps runtime-rendered provisioning strings out of this assertion.
async function staticMarkupLocale(browser, origin) {
  const { context, page, seen } = await openPage(browser, origin, { width: 1440, height: 900 }, { saved: [], i18n: true });
  await setLang(page, "en");
  for (const file of ["settings-provision.html", "azure-scope-dialog.html"]) {
    const html = fs.readFileSync(path.join(ROOT, "templates/settings/panels", file), "utf8");
    const leftover = await page.evaluate(async (markup) => {
      const hangul = /[\uac00-\ud7a3]/;
      const host = new DOMParser().parseFromString("<div>" + markup + "</div>", "text/html").body.firstElementChild;
      host.querySelectorAll("[hidden]").forEach((node) => node.removeAttribute("hidden"));
      host.querySelectorAll("[id]").forEach((node) => node.removeAttribute("id"));
      document.body.appendChild(document.adoptNode(host));
      window.fdaiV1I18n.apply("en", host);
      await new Promise((resolve) => setTimeout(resolve, 300));
      window.fdaiV1I18n.apply("en", host);
      const found = [];
      const walker = document.createTreeWalker(host, NodeFilter.SHOW_TEXT);
      for (let node = walker.nextNode(); node; node = walker.nextNode()) {
        const value = node.nodeValue.trim();
        if (value && hangul.test(value) && !node.parentElement.closest("[data-i18n-skip]")) found.push("text: " + value);
      }
      host.querySelectorAll("*").forEach((node) => {
        if (node.closest("[data-i18n-skip]")) return;
        node.getAttributeNames().forEach((name) => {
          const value = node.getAttribute(name) || "";
          if (hangul.test(value)) found.push(name + ": " + value);
        });
      });
      host.remove();
      return found;
    }, html);
    check(`static markup of ${file} has no Korean left in English`, leftover.length === 0, leftover);
  }
  check("static markup locale check raised no page errors", seen.errors.length === 0, seen.errors);
  await context.close();
}

// The readiness card is rendered from one API read, so every string in it (heading, count, banner,
// rows and their detail panel) must be redrawn on a language change.
async function readinessCardLocale(browser, origin) {
  const { context, page, seen } = await openPage(browser, origin, { width: 1440, height: 900 }, { saved: [], readiness: READINESS, i18n: true });
  await page.waitForSelector("#slAzReadinessGrid [data-readiness-domain]");
  const copy = {
    ko: { title: "수집 준비 상태", badge: `${READINESS.domains.length}개`, blocked: "막힘", command: "관리자에게 전달할 명령" },
    en: { title: "Collection readiness", badge: String(READINESS.domains.length), blocked: "Blocked", command: "Command for an administrator" },
  };
  const title = async () => ((await page.locator("#slAzReadinessTitle").textContent()) || "").trim();
  check("readiness fixture covers the nine shipped domains", READINESS.domains.length === 9, READINESS.domains.length);
  const blocked = READINESS.domains.filter((d) => d.status === "degraded").map((d) => d.domain);
  for (const [step, lang] of [["initial", "ko"], ["switch to English", "en"], ["switch back to Korean", "ko"], ["second switch to English", "en"]]) {
    await setLang(page, lang);
    const c = copy[lang];
    const tag = `readiness card, ${step}`;
    const rows = await page.locator("#slAzReadinessGrid [data-readiness-domain]").evaluateAll((nodes) => nodes.map((n) => [n.dataset.readinessDomain, n.innerText]));
    check(`[${tag}] title`, (await title()) === c.title, await title());
    check(`[${tag}] count`, (await text(page, "#slAzReadinessBadgeText")) === c.badge, await text(page, "#slAzReadinessBadgeText"));
    check(`[${tag}] one row per domain`, JSON.stringify(rows.map((r) => r[0]).sort()) === JSON.stringify(READINESS.domains.map((d) => d.domain).sort()), rows);
    check(`[${tag}] blocked collection comes first`, rows.slice(0, blocked.length).every(([d, label]) => blocked.includes(d) && label.includes(c.blocked)), rows);
    const whole = await text(page, "#slAzReadinessCard");
    if (lang === "en") check(`[${tag}] no Korean left`, !HANGUL.test(whole), whole.split("\n").filter((line) => HANGUL.test(line)));
    else check(`[${tag}] the private cluster note is Korean`, HANGUL.test(await text(page, "#slAzReadinessPrivateAksBanner")));
    await shot(page, `30-readiness-${step.replace(/ /g, "-")}-${lang}`, "#slAzReadinessCard");
    // The detail panel gives the command that an administrator has to run.
    await page.locator("#slAzReadinessGrid [data-readiness-domain]").first().click();
    const detail = await text(page, "#fdaiPartsDrawer");
    check(`[${tag}] detail panel has the command`, detail.includes(c.command) && detail.includes("az example --scope <SUBSCRIPTION_ID>"), detail);
    if (lang === "en") check(`[${tag}] detail panel has no Korean`, !HANGUL.test(detail), detail);
    await page.keyboard.press("Escape");
    await page.waitForFunction(() => !document.getElementById("fdaiDrawerBackdrop") || document.getElementById("fdaiDrawerBackdrop").hidden || !document.getElementById("fdaiDrawerBackdrop").classList.contains("is-open"));
  }
  check("language changes redraw the readiness card without another read", seen.readinessCalls === 1, seen.readinessCalls);

  await page.reload({ waitUntil: "load" });
  await page.waitForSelector("#slAzReadinessGrid [data-readiness-domain]");
  const reloaded = await text(page, "#slAzReadinessCard");
  check("readiness card loads in English when English is saved", (await title()) === copy.en.title && !HANGUL.test(reloaded), reloaded.split("\n").filter((line) => HANGUL.test(line)));
  check("readiness card raised no page errors", seen.errors.length === 0, seen.errors);
  await context.close();
}

async function stepNavigationAndValidation(browser, origin) {
  const { context, page, seen } = await openPage(browser, origin, { width: 1440, height: 900 }, { saved: [], subDelay: 1400, rgDelay: 300 });
  await page.click("#slAzScopeOpenBtn");
  check("step 1 shows structured subscription skeleton while loading", (await page.locator('#slAzScopeSubList [role="status"][aria-busy="true"] .az-scope-skel-row').count()) >= 3);
  await page.waitForSelector("#slAzScopeSubList .az-scope-sub-row:not(.az-scope-skel-row)");

  // Jump directly to Step 3 with 0 subscriptions selected
  await page.click('#slAzScopeSteps [data-az-step-ind="3"]');
  check("clicking step 3 navigates directly to review", (await page.getAttribute('#slAzScopeSteps [data-az-step-ind="3"]', "aria-current")) === "step");
  check("step 1 indicator marks missing subscription", (await page.getAttribute('#slAzScopeSteps [data-az-step-ind="1"]', "data-az-step-invalid")) === "true" && (await text(page, '[data-az-step-issue="1"]')) === "누락");
  check("review shows validation alert for missing step 1", (await page.locator("#slAzScopeValidation").isVisible()) && (await text(page, "#slAzScopeValidation")).includes("구독 선택"));
  check("save button stays disabled while step 1 is missing", await page.locator("#slAzScopeNextBtn").isDisabled());

  // Use CTA to jump back to Step 1 and pick a subscription
  await page.click('#slAzScopeValidation [data-az-fix-step="1"]');
  check("fix button returns to step 1", (await page.getAttribute('#slAzScopeSteps [data-az-step-ind="1"]', "aria-current")) === "step");
  await page.check(`[data-az-sub-check="${SUB_A}"]`);
  check("selecting a subscription clears step 1 missing marker", (await page.getAttribute('#slAzScopeSteps [data-az-step-ind="1"]', "data-az-step-invalid")) === null);

  // Click Step 2 directly, switch to resourceGroups with 0 RGs selected, then jump to Step 3
  await page.click('#slAzScopeSteps [data-az-step-ind="2"]');
  await page.waitForSelector(subCard(SUB_A));
  await pickMode(page, SUB_A, "resourceGroups");
  await page.waitForSelector(`${subCard(SUB_A)} .az-scope-rg-row:not(.az-scope-skel-row)`);
  await page.click('#slAzScopeSteps [data-az-step-ind="3"]');
  check("step 2 indicator marks missing resource groups", (await page.getAttribute('#slAzScopeSteps [data-az-step-ind="2"]', "data-az-step-invalid")) === "true" && (await text(page, '[data-az-step-issue="2"]')) === "누락");
  check("review lists step 2 validation issue and blocks save", (await page.locator("#slAzScopeValidation").isVisible()) && (await text(page, "#slAzScopeValidation")).includes("리소스 그룹") && (await page.locator("#slAzScopeNextBtn").isDisabled()));

  // Jump back to Step 2 via fix button, choose one RG, return to Step 3 via clickable indicator
  await page.click('#slAzScopeValidation [data-az-fix-step="2"]');
  check("fix button returns to step 2", (await page.getAttribute('#slAzScopeSteps [data-az-step-ind="2"]', "aria-current")) === "step");
  await page.check(`${subCard(SUB_A)} [data-az-rg-check="rg-app"]`);
  check("selecting a resource group clears step 2 missing marker", (await page.getAttribute('#slAzScopeSteps [data-az-step-ind="2"]', "data-az-step-invalid")) === null);
  await page.click('#slAzScopeSteps [data-az-step-ind="3"]');
  check("review clears validation alert and enables save once valid", (await page.locator("#slAzScopeValidation").isHidden()) && (await page.locator("#slAzScopeNextBtn").isEnabled()));
  check("step navigation and validation raised no page errors", seen.errors.length === 0, seen.errors);
  await context.close();
}

(async () => {
  const playwright = loadPlaywright();
  if (!playwright) {
    console.error("needs-infrastructure: playwright is not installed");
    process.exit(2);
  }
  let browser;
  try {
    browser = await playwright.chromium.launch();
  } catch (error) {
    console.error("needs-infrastructure: chromium could not start: " + String(error.message).split("\n")[0]);
    process.exit(2);
  }
  const server = LIVE_ORIGIN ? null : await startServer();
  const origin = LIVE_ORIGIN || "http://127.0.0.1:" + server.address().port;
  try {
    for (const scenario of [desktopFlow, automaticScope, savedAndKeyboard, mobileAndFailures, refusedChanges, rolesDisconnectAndLocale, staticMarkupLocale, readinessCardLocale, stepNavigationAndValidation]) {
      try {
        await scenario(browser, origin);
      } catch (error) {
        failures.push(scenario.name + " aborted :: " + String(error.message).split("\n")[0]);
      }
    }
  } finally {
    await browser.close();
    if (server) server.close();
  }
  console.log(`azure scope browser check: ${passed} passed, ${failures.length} failed`);
  failures.forEach((failure) => console.log("FAIL " + failure));
  process.exit(failures.length ? 1 : 0);
})();
