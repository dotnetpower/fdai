// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check for the first-discovery screen: shipped shell and CSS, fixture Core answers.
//
// Run: node console_rs/tests/first_discovery_browser.check.cjs
// Set FDAI_DISCOVERY_SHOTS=<dir> to also save screenshots. Exit codes: 0 = passed, 1 = failed.
const assert = require("node:assert/strict");
const path = require("node:path");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");

const CATEGORY_IDS = ["compute", "network", "data", "security", "other"];
const TYPES = [["compute.vm", 0], ["network.interface", 1], ["network.nsg", 1], ["disk", 2], ["managed-identity", 3], ["log-workspace", 4]];
const LONG = "platform-connectivity-prod-example-region-hub-network-001";
const id = (n) => `00000000-0000-0000-0000-${String(n).padStart(12, "0")}`;
const SIZES = Array.from({ length: 54 }, (_, i) => (i === 0 ? 900 : 20 + (i * 37) % 240));
const DENIED = [14, 37];

function resources(n, upTo) {
  return Array.from({ length: upTo }, (_, i) => {
    const [type, category] = TYPES[(i + n) % TYPES.length];
    return [n === 0 && i < 700 ? 0 : i % 2, category, type, `${type.split(".").pop()}-${LONG}-${i}`, "example-region"];
  });
}

// `done` subscriptions are read, the next eight are being read.
function board(stage, done, extra = {}) {
  const now = Date.now();
  const subscriptions = SIZES.map((size, n) => {
    const denied = DENIED.includes(n);
    const status = denied ? "denied" : n < done ? "done" : n < done + 8 && stage === "resources" ? "scanning" : "waiting";
    const found = status === "done" ? size : status === "scanning" ? Math.floor(size / 2) : 0;
    const categories = [0, 0, 0, 0, 0];
    resources(n, found).forEach((r) => { categories[r[1]] += 1; });
    return {
      id: id(n), name: denied ? null : n % 3 ? `Subscription ${n}` : `sub-${LONG}-${n}`, status, reason: denied ? "arm_forbidden" : null,
      found, expected: denied ? null : size, groups: denied ? 0 : 2, categories,
      started_ms: found ? now - 9000 : null, finished_ms: status === "done" ? now - 5000 + n : null,
    };
  });
  const complete = stage === "done";
  return {
    state: complete ? "complete" : "running", id: 7, now_ms: now, started_ms: now - 20000, finished_ms: complete ? now : null,
    stage, step: stage === "relations" ? "security" : "", stage_share: 0.5, share: { checking: 0, resources: 0.2, relations: 0.6, done: 1 }[stage],
    problem: null, identity: { object_id: id(900), application: true }, expected: 7000, category_ids: CATEGORY_IDS,
    subscriptions: stage === "checking" ? [] : subscriptions,
    relations: { found: complete ? 12345 : 0, rows_read: 0, rows_total: null, partial: false },
    rules: { state: complete ? "done" : "waiting", resources_checked: complete ? 6800 : null }, ...extra,
  };
}

function detail(state, url) {
  const n = SIZES.findIndex((_, i) => id(i) === url.searchParams.get("id"));
  const sub = state.board.subscriptions[n];
  const items = resources(n, sub.found);
  const after = url.searchParams.get("reading") === "0" ? Number(url.searchParams.get("after")) : 0;
  const page = items.slice(after, after + 400);
  return {
    id: sub.id, run: 7, reading: 0, after, listed: items.length, found: items.length,
    groups: [0, 1].map((g) => ({ name: `rg-${LONG}-${g}`, found: items.filter((r) => r[0] === g).length, expected: resources(n, SIZES[n]).filter((r) => r[0] === g).length })),
    items: page, links: state.board.relations.found ? { contains: 90, attached_to: 40, authorization_targets: 20, depends_on: 9 } : {},
  };
}

async function open(browser, origin, first, { lang = "ko", dark = false, width = 1440, height = 900, font = "" } = {}) {
  const context = await browser.newContext({ viewport: { width, height }, permissions: ["clipboard-read", "clipboard-write"] });
  await context.addInitScript(([l, d]) => {
    localStorage.setItem("fdai-console-browser-prefs", JSON.stringify({ lang: l }));
    if (d) localStorage.setItem("fdai-mockup-theme", "dark");
  }, [lang, dark]);
  const page = await context.newPage();
  page.setDefaultTimeout(7500);
  const state = { board: first, asked: 0, slow: 0, errors: [], paths: [] };
  await page.route("**/api/v1/settings/outbound-paths", (route) => route.fulfill({ json: { items: state.paths, core_reported: true } }));
  page.on("pageerror", (error) => { if (/first-discovery|fdisc/i.test(`${error.stack}`)) state.errors.push(String(error)); });
  await page.route("**/api/v1/settings/first-discovery", (route) => {
    state.asked += 1;
    return state.board ? route.fulfill({ json: state.board }) : route.fulfill({ status: 503, json: {} });
  });
  await page.route("**/api/v1/settings/first-discovery/subscription?**", async (route) => {
    const answer = detail(state, new URL(route.request().url()));
    if (state.slow) await new Promise((done) => setTimeout(done, state.slow));
    return route.fulfill({ json: answer }).catch(() => {});
  });
  await page.goto(`${origin}/overview/dashboard`);
  if (font) await page.addStyleTag({ content: `.fdisc, .fdisc-dock { --cs-font: ${font} !important; }` });
  const part = (name) => page.locator(`[data-fdisc="${name}"]`);
  return { context, page, state, part, dialog: page.locator("dialog.fdisc"), dock: page.locator(".fdisc-dock") };
}

async function shot(page, name) {
  if (process.env.FDAI_DISCOVERY_SHOTS) await page.screenshot({ path: path.join(process.env.FDAI_DISCOVERY_SHOTS, `${name}.png`) });
}

// Boxes that spill out of their parent, and neighbours in a row that cover each other.
const LAYOUT = () => {
  const root = document.querySelector("dialog.fdisc");
  // A square that is still popping in is larger than its place. Only the finished picture is measured.
  root.getAnimations({ subtree: true }).forEach((one) => { try { one.finish(); } catch { /* it has no end */ } });
  const bad = [];
  const label = (e) => `${e.className || e.tagName}: ${e.textContent.trim().slice(0, 40)}`;
  const seen = (e) => e.offsetParent && !e.closest(".fdisc-say, .fdisc-tip") && getComputedStyle(e).display !== "inline";
  for (const e of [...root.querySelectorAll("*")].filter(seen)) {
    if (e.scrollWidth > e.clientWidth + 1 && getComputedStyle(e).overflowX === "visible") bad.push(`overflow ${label(e)}`);
    const boxes = [...e.children].filter((c) => seen(c) && !c.matches(".fdisc-row")).map((c) => [c, c.getBoundingClientRect()]);
    boxes.forEach(([a, x], i) => boxes.slice(i + 1).forEach(([b, y]) => {
      if (Math.min(x.right, y.right) - Math.max(x.left, y.left) > 1 && Math.min(x.bottom, y.bottom) - Math.max(x.top, y.top) > 1) bad.push(`overlap ${label(a)} / ${label(b)}`);
    }));
  }
  if (root.scrollWidth > root.clientWidth + 1) bad.push("dialog scrolls sideways");
  return bad.slice(0, 5);
};

const pathOf = (id, host, firewall_name, name, cause) => ({
  id, host, firewall_name, port: 443, service: "core-control-plane", name, effect: name, state: cause ? "checking" : "open",
  cause: cause || null, failing_since: 1, checked_at: 2, private_address: false,
});
const BLOCKED = [
  pathOf("azure-identity", "example.login.microsoft.com", "*.login.microsoft.com", { ko: "관리 ID 로그인", en: "Sign-in of the managed identity" }, "cut_off"),
  pathOf("azure-resources", "management.azure.com", "management.azure.com", { ko: "Azure 자원 수집과 조치", en: "Reading and changing Azure resources" }, "no_answer"),
  pathOf("azure-people", "graph.microsoft.com", "graph.microsoft.com", { ko: "사람과 그룹 정보", en: "People and groups" }, "name_not_found"),
  pathOf("azure-prices", "prices.azure.com", "prices.azure.com", { ko: "Azure 가격표", en: "Azure price list" }, null),
];

const SCENARIOS = {
  async "progress, follow, search and filter"(browser, origin) {
    const { page, state, part, dialog } = await open(browser, origin, board("checking", 0));
    await dialog.waitFor();
    assert.equal(await part("percent").textContent(), "0");
    assert.equal(await part("left").textContent(), "시간 계산 중");
    assert.doesNotMatch(await part("key").innerText(), /\d/, "a value that is not measured is not shown as 0");
    state.board = board("resources", 0);
    await page.locator(".fdisc-row").first().waitFor();
    assert.equal(await page.locator(".fdisc-row").count(), 54);
    assert.match(await part("name").textContent(), new RegExp(`sub-${LONG}-0`), "the largest reading subscription is followed");
    await page.waitForFunction(() => document.querySelectorAll(".fdisc-group i[style]").length > 0);
    assert.match(await page.locator(".fdisc-group em").first().textContent(), /한 칸 7개/);
    assert.match(await part("step1").innerText(), /\/ 7,000개/);
    assert.match(await part("left").textContent(), /^약 .+ 남음$/);
    state.board = board("resources", 20);
    await page.waitForFunction((name) => !document.querySelector('[data-fdisc="name"]').textContent.endsWith(name), `${LONG}-0`);
    await part("find").fill(id(13).slice(-2));
    assert.equal(await page.locator(".fdisc-row:visible").count(), 1);
    await part("find").fill("nothing");
    assert.equal(await part("none").textContent(), "조건에 맞는 구독이 없습니다.");
    await part("find").fill("");
    await page.locator('[data-filter="done"]').click();
    assert.equal(await page.locator(".fdisc-row:visible").count(), 19);
    return state;
  },
  async "a subscription without access"(browser, origin) {
    const { page, state, part } = await open(browser, origin, board("resources", 12));
    await page.locator('[data-filter="denied"]').click();
    await page.locator(".fdisc-row:visible").first().click();
    assert.equal(await part("follow").getAttribute("aria-pressed"), "false");
    const command = await page.locator(".fdisc-deny code").textContent();
    assert.equal(command, `az role assignment create --assignee-object-id ${id(900)} --assignee-principal-type ServicePrincipal --role Reader --scope /subscriptions/${id(14)}`);
    await page.locator("[data-fdisc-copy]").click();
    await page.waitForFunction(() => document.querySelector("[data-fdisc-copy]").textContent === "복사했습니다");
    assert.equal(await page.evaluate(() => navigator.clipboard.readText()), command);
    await page.waitForTimeout(1200);
    assert.equal(await part("name").textContent(), id(14), "a chosen subscription stays chosen");
    await shot(page, "denied");
    return state;
  },
  async "small view, result and one-time opening"(browser, origin) {
    const { page, state, part, dialog, dock } = await open(browser, origin, board("resources", 12));
    await dialog.waitFor();
    await page.keyboard.press("Escape");
    await dock.waitFor();
    assert.equal(await dialog.isVisible(), false);
    assert.match(await dock.innerText(), /첫 탐색 20%\s+구독 12 \/ 54/);
    await shot(page, "dock");
    await page.reload();
    await dock.waitFor();
    assert.equal(await dialog.isVisible(), false, "the small view is kept on the next page");
    state.board = board("done", 54);
    await page.waitForFunction(() => document.querySelector(".fdisc-dock b").textContent === "첫 탐색 완료");
    await dock.click();
    assert.equal(await part("title").textContent(), "첫 리소스 탐색 완료");
    assert.match(await part("note").textContent(), /관계 12,345개를 찾았습니다\. 대시보드는 리소스 그룹도 함께 세어 더 많습니다\. 읽지 못한 구독 2개는 빠져 있습니다\.$/);
    await page.waitForFunction(() => document.querySelectorAll(".fdisc-live .is-link").length === 4);
    const asked = state.asked;
    await page.waitForTimeout(2500);
    assert.equal(state.asked, asked, "a finished discovery is not polled");
    await part("small").click();
    assert.equal(await dock.isVisible(), false);
    await page.reload();
    await page.waitForTimeout(800);
    assert.equal(await page.locator("dialog.fdisc").count(), 0, "a result that was closed does not open again");
    return state;
  },
  async "an existing installation sees nothing, a starting Core is asked again"(browser, origin) {
    const old = await open(browser, origin, { state: "none" });
    await old.page.waitForTimeout(800);
    assert.equal(await old.dialog.count(), 0);
    await old.page.reload();
    await old.page.waitForTimeout(800);
    assert.equal(old.state.asked, 1, "the answer is remembered for the session");
    await old.context.close();
    const { state, dialog } = await open(browser, origin, null);
    state.board = { state: "unavailable" };
    assert.equal(await dialog.count(), 0);
    state.board = { state: "unknown" };
    await new Promise((done) => setTimeout(done, 3300));
    state.board = board("resources", 3);
    await dialog.waitFor();
    return state;
  },
  async "problems and English"(browser, origin) {
    const { page, state, part } = await open(browser, origin, board("checking", 0, { problem: "arm_no_subscriptions" }), { lang: "en" });
    await part("problem").waitFor();
    assert.match(await part("problem").textContent(), /^No subscription can be read yet/);
    assert.equal(await part("left").textContent(), "Trying again");
    // The last answer comes while a page of resources is still loading.
    state.slow = 1500;
    state.board = board("relations", 54);
    await part("problem").waitFor({ state: "hidden" });
    assert.match(await part("step2").innerText(), /Reading security/);
    const korean = await page.evaluate(() => document.querySelector("dialog.fdisc").innerText.match(/[가-힣]+/g));
    assert.equal(korean, null, `Korean text on the English screen: ${korean}`);
    state.board = board("done", 54);
    await page.waitForFunction(() => document.querySelectorAll(".fdisc-live .is-link").length === 4);
    return state;
  },
};
for (const [lang, width, height] of [["ko", 1440, 900], ["en", 1440, 900], ["ko", 390, 844], ["en", 390, 844]]) {
  SCENARIOS[`blocked addresses ${lang} ${width}`] = async (browser, origin) => {
    const { page, state, part } = await open(browser, origin, board("checking", 0, { problem: "identity_unavailable" }), { lang, width, height });
    await part("problem").waitFor();
    assert.doesNotMatch(await page.locator("dialog.fdisc").innerText(), /identity_unavailable/, "no code of the program");
    assert.equal(await page.locator(".fdisc-paths").count(), 0, "nothing is called blocked before it was tested");
    state.paths = BLOCKED;
    await page.locator(".fdisc-paths").waitFor({ timeout: 15000 });
    assert.match(await part("problem").textContent(), /\*\.login\.microsoft\.com, management\.azure\.com\./);
    const lists = page.locator(".fdisc-paths ul");
    assert.deepEqual(await lists.nth(0).locator("b").allTextContents(), ["*.login.microsoft.com", "management.azure.com"]);
    assert.deepEqual(await lists.nth(1).locator("b").allTextContents(), ["graph.microsoft.com"]);
    assert.match(await page.locator(".fdisc-paths > p").textContent(), lang === "ko" ? /저절로 이어집니다/ : /continues by itself/);
    assert.deepEqual(await page.evaluate(LAYOUT), []);
    if (lang === "en") assert.equal(await page.evaluate(() => document.querySelector("dialog.fdisc").innerText.match(/[가-힣]+/g)), null);
    await page.locator("[data-fdisc-copy]").click();
    await page.waitForFunction(() => /복사했습니다|Copied/.test(document.querySelector("[data-fdisc-copy]").textContent));
    const request = await page.evaluate(() => navigator.clipboard.readText());
    for (const host of ["*.login.microsoft.com", "management.azure.com", "graph.microsoft.com"]) assert.ok(request.includes(`- ${host}  TCP 443`), request);
    assert.ok(!request.includes("prices.azure.com"), "an open address is not requested");
    await page.waitForTimeout(1500);
    assert.match(await page.locator("[data-fdisc-copy]").textContent(), /복사했습니다|Copied/, "the answer stays while the state is read again");
    await page.locator(".fdisc-paths").scrollIntoViewIfNeeded();
    await shot(page, `blocked-${lang}-${width}`);
    state.board = board("resources", 3);
    await page.locator(".fdisc-paths").waitFor({ state: "detached" });
    assert.equal(await part("problem").isVisible(), false);
    return state;
  };
}
// Text is wider where the Console's own font is not installed, as on the CI runner.
const WIDE = '"DejaVu Sans", Verdana, sans-serif';
for (const [width, height] of [[1440, 900], [993, 641], [390, 844]]) {
  for (const [lang, font, label] of [["ko", "", "ko"], ["en", "", "en"], ["en", WIDE, "en wide font"]]) {
    SCENARIOS[`layout ${width}x${height} ${label}`] = async (browser, origin) => {
      const { page, state, part } = await open(browser, origin, board("resources", 12), { width, height, lang, font, dark: lang === "en" });
      for (const [name, next] of [["reading", board("resources", 12)], ["relations", board("relations", 54, { problem: "arg_throttled" })], ["done", board("done", 54)]]) {
        state.board = next;
        const at = { reading: "step1", relations: "step2", done: "note" }[name];
        await page.waitForFunction(([a, n]) => (n === "done" ? /12,345/.test(document.querySelector(`[data-fdisc="${a}"]`).textContent) : document.querySelector(`[data-fdisc="${a}"].is-on`)), [at, name]);
        await page.waitForTimeout(700);
        assert.deepEqual(await page.evaluate(LAYOUT), [], `${name} at ${width}x${height}`);
        await shot(page, `${name}-${width}-${label}`);
        if (name === "reading") {
          await page.locator('[data-filter="denied"]').click();
          await page.locator(".fdisc-row:visible").first().click();
          assert.deepEqual(await page.evaluate(LAYOUT), [], `denied at ${width}x${height}`);
          await shot(page, `denied-${width}-${label}`);
          await page.locator('[data-filter="all"]').click();
          await part("follow").click();
        }
      }
      return state;
    };
  }
}

async function run() {
  const playwright = loadPlaywright();
  if (!playwright) {
    console.error("playwright is not installed; set NODE_PATH to a checkout that has it");
    return 1;
  }
  const server = await startServer();
  const origin = `http://127.0.0.1:${server.address().port}`;
  const browser = await playwright.chromium.launch();
  let failed = 0;
  const waiting = Object.entries(SCENARIOS);
  // Four pages at once: more would delay the frames that the layout checks measure.
  await Promise.all(Array.from({ length: 4 }, async () => {
    for (let next = waiting.shift(); next; next = waiting.shift()) await check(...next);
  }));
  async function check(name, scenario) {
    try {
      const state = await scenario(browser, origin);
      assert.deepEqual(state.errors, []);
      console.log(`ok - ${name}`);
    } catch (error) {
      failed += 1;
      console.error(`not ok - ${name}\n${error.stack}`);
    }
  }
  await browser.close();
  server.close();
  return failed ? 1 : 0;
}

run().then((code) => process.exit(code), (error) => {
  console.error(error);
  process.exit(1);
});
