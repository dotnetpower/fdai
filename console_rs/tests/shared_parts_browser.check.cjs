// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check of the shared parts (window.FdaiParts) on their sample page and on one real screen.
//
// Run: node console_rs/tests/shared_parts_browser.check.cjs
// Exit codes: 0 = passed, 1 = failed, 2 = needs-infrastructure (no Playwright browser).
// FDAI_PARTS_SHOTS=<dir> also saves pictures.
const path = require("node:path");
const harness = require("./detail_panel_browser.check.cjs");
const { drawerProblems } = require("./drawer_contract.cjs");

const SAMPLES = "/labs/components-overview";
const COVERAGE = "/operations/detection-readiness";
const ROWS = "#sharedPartsSamples .fp-split .fp-row";
const TITLES = ".ov-dr-sec-title, .drawer-tech-details > summary > span:first-child";
const THREATS = {
  entries: [
    { trend_id: "T01", coverage_state: "blindspot_unknown", evidence_source: "unobserved", freshness_lag_secs: 160, observed_assets: 0, total_assets: 0, ownership_layer: "native_control_plane", subscription_id: "00000000-0000-4000-8000-000000000001" },
    { trend_id: "T02", coverage_state: "degraded_stale", evidence_source: "pg_ontology_coverage:sensor_heartbeats", freshness_lag_secs: 3116, observed_assets: 1, total_assets: 1396, ownership_layer: "native_control_plane", subscription_id: "00000000-0000-4000-8000-000000000001" },
    { trend_id: "T03", coverage_state: "verified_covered", evidence_source: "pg_ontology_coverage:living_dynamic_rules", freshness_lag_secs: 20, observed_assets: 4, total_assets: 4, ownership_layer: "governed_orchestration", subscription_id: "00000000-0000-4000-8000-000000000001" },
  ],
  specs: [
    { trend_id: "T01", slug: "identity_session_token_hijack", default_autonomy: "autonomy.a3_e", execution_path: "direct_api", primary_agents: ["Huginn"], requires_independent_effect_check: true },
    { trend_id: "T02", slug: "security_visibility_sensor_gap", default_autonomy: "autonomy.a2", execution_path: "tool_call", primary_agents: ["Huginn", "Saga"], requires_independent_effect_check: false },
    { trend_id: "T03", slug: "living_rule_evolution_threat_intel", default_autonomy: "autonomy.a1", execution_path: "workflow", primary_agents: ["Saga"], requires_independent_effect_check: true },
  ],
  summary: { verified_count: 1, degraded_count: 1, blindspot_count: 1 },
  fleet_summary: { subscriptions_monitored: 1, telemetry_mode: "pg_ontology_coverage" },
  registered_security_action_types: [],
};

async function main() {
  const playwright = harness.loadPlaywright();
  let browser;
  try {
    browser = await playwright.chromium.launch();
  } catch (err) {
    console.log(JSON.stringify({ status: "needs-infrastructure", reason: String((err && err.message) || "playwright not installed").slice(0, 200) }));
    return 2;
  }
  const server = await harness.startServer({ runtimeAssets: true });
  const origin = `http://127.0.0.1:${server.address().port}`;
  const checks = [];

  async function scene(name, url, { width = 1440, height = 900, lang = "ko", dark = false } = {}, steps) {
    const context = await browser.newContext({ viewport: { width, height } });
    const page = await context.newPage();
    page.setDefaultTimeout(8000);
    page.setDefaultNavigationTimeout(30000); // a busy computer needs longer for a whole page
    const errors = [];
    const check = (what, ok, detail) => checks.push({ name: `${name}: ${what}`, ok: Boolean(ok), detail });
    page.on("pageerror", (e) => errors.push(e.message));
    await page.addInitScript(([l, d]) => {
      localStorage.setItem("fdai-console-browser-prefs", JSON.stringify({ lang: l }));
      if (d) localStorage.setItem("fdai-mockup-theme", "dark");
    }, [lang, dark]);
    await page.route("**/api/v1/operations/threat-coverage-matrix", (r) => r.fulfill({ json: THREATS }));
    try {
      await page.goto(origin + url, { waitUntil: "load" });
      await page.waitForTimeout(300);
      await steps(page, check);
      if (process.env.FDAI_PARTS_SHOTS) await page.screenshot({ path: path.join(process.env.FDAI_PARTS_SHOTS, `${name.replace(/\W+/g, "-")}.png`) });
      check("no page error", errors.length === 0, errors);
      check("no sideways scroll", await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    } catch (err) {
      check("finished", false, String(err && err.message).slice(0, 300));
    }
    await context.close();
  }

  const open = (page) => page.evaluate(() => !document.getElementById("fdaiDrawerBackdrop").hidden);
  const drawer = (page) => page.locator("#fdaiDrawerPanel");
  // Reads until the answer is right and gives back the last one. The browser tells the page about a new
  // window width with its next frame, and a busy computer can draw that frame later than any fixed pause.
  const until = async (read, right) => {
    const end = Date.now() + 5000;
    let seen = await read();
    while (!right(seen) && Date.now() < end) {
      await new Promise((resolve) => setTimeout(resolve, 20));
      seen = await read();
    }
    return seen;
  };
  const titles = (page) => drawer(page).locator(TITLES).allInnerTexts();

  await Promise.all([
    scene("details arrive later", SAMPLES, {}, async (page, check) => {
      // Click and read in one step: on a busy computer the details arrive before a second request to the page.
      const first = await page.evaluate(([rows, heads]) => {
        const row = document.querySelector(rows);
        row.focus();
        row.click();
        const panel = document.getElementById("fdaiDrawerPanel");
        return { loading: Boolean(panel.querySelector(".fp-loading")?.checkVisibility()), titles: [...panel.querySelectorAll(heads)].map((e) => e.innerText) };
      }, [ROWS, TITLES]);
      check("a skeleton shows while loading", first.loading);
      check("known facts show at once", first.titles.join(">") === "요약>대상>지금 할 일>판단 근거>추적 정보", first.titles);
      const problems = await drawerProblems(page, { needsNext: true });
      check("a complete panel", problems.length === 0, problems);
      check("the reading order", (await titles(page)).join(">") === "요약>대상>지금 할 일>내용>처리 과정>추적 정보", await titles(page));
      check("references stay closed", await drawer(page).locator("details").evaluate((d) => !d.open));
      await page.keyboard.press("Escape");
      await page.waitForTimeout(150);
      check("Escape closes it", !(await open(page)));
      check("focus goes back to the row", await page.evaluate((s) => document.activeElement === document.querySelector(s), ROWS));
    }),
    scene("details fail once", SAMPLES, {}, async (page, check) => {
      await page.locator(ROWS).nth(1).click();
      await drawer(page).locator(".fp-state.is-error").waitFor();
      const text = await drawer(page).innerText();
      check("the reader is told", text.includes("불러오지 못했습니다") && !/503|HTTP|Error/.test(text), text.slice(0, 200));
      check("known facts stay", (await titles(page)).includes("지금 할 일"));
      await drawer(page).getByRole("button", { name: "다시 시도" }).click();
      await drawer(page).getByText("처리 과정").waitFor();
      const problems = await drawerProblems(page, { needsNext: true });
      check("a second try fills it", problems.length === 0, problems);
    }),
    scene("another item before the first arrives", SAMPLES, {}, async (page, check) => {
      await page.locator(ROWS).first().click();
      await page.keyboard.press("Escape");
      await page.locator(ROWS).nth(3).click();
      await page.waitForTimeout(1000);
      const text = await drawer(page).innerText();
      check("the late answer is dropped", text.includes("기록이 없는 항목") && !text.includes("승인 대기"), text.slice(0, 200));
      check("an item without records says so", text.includes("기록된 상세 내용이 없습니다"));
    }),
    scene("keyboard", SAMPLES, {}, async (page, check) => {
      await page.locator(ROWS).first().focus();
      await page.keyboard.press("Enter");
      check("Enter opens it", await open(page));
      check("focus moves into the panel", await page.evaluate(() => document.getElementById("fdaiDrawerPanel").contains(document.activeElement)));
      await page.keyboard.press("Escape");
    }),
    scene("long list", SAMPLES, {}, async (page, check) => {
      const card = page.locator("#sharedPartsSamples > .fp-card");
      check("starts with one page", (await card.locator(".fp-row").count()) === 5);
      await card.locator(".fp-more").click();
      check("grows by one page", (await card.locator(".fp-row").count()) === 10);
      check("says how many are left", (await card.locator(".fp-more").innerText()).includes("남은 35건"), await card.locator(".fp-more").innerText());
    }),
    scene("busy button", SAMPLES, {}, async (page, check) => {
      const btn = page.locator("#sharedPartsSamples").getByRole("button", { name: "승인", exact: true });
      check("shows that it works", await btn.evaluate((b) => { b.click(); return b.getAttribute("aria-busy") === "true"; }));
      check("comes back", (await until(() => btn.getAttribute("aria-busy"), (busy) => busy === null)) === null);
    }),
    scene("English at 993", SAMPLES, { width: 993, height: 641, lang: "en" }, async (page, check) => {
      const korean = (await page.locator("#sharedPartsSamples").innerText()).match(/[가-힣]+/g);
      check("no Korean on the samples", !korean, korean);
      await page.locator(ROWS).first().click();
      const problems = await drawerProblems(page, { lang: "en", needsNext: true });
      check("a complete panel", problems.length === 0, problems);
    }),
    scene("phone in dark", SAMPLES, { width: 390, height: 844, dark: true }, async (page, check) => {
      const low = await page.locator("#sharedPartsSamples").locator("button:visible, a:visible").evaluateAll((els) => els.filter((e) => !e.classList.contains("fp-link") && e.getBoundingClientRect().height < 44).map((e) => e.textContent.slice(0, 20)));
      check("touch targets are 44px", low.length === 0, low);
      await page.locator(ROWS).first().click();
      const problems = await drawerProblems(page, { needsNext: true });
      check("a complete panel", problems.length === 0, problems);
      check("no pin where it cannot stand beside the page", !(await drawer(page).locator("[data-float-pin]").isVisible()));
      check("the panel fills the width", await drawer(page).evaluate((p) => Math.round(p.getBoundingClientRect().width) === innerWidth));
    }),
    ...["ko", "en"].map((lang) => scene(`pin ${lang}`, SAMPLES, { lang }, async (page, check) => {
      const pin = drawer(page).locator("[data-float-pin]");
      const look = () => page.evaluate(() => {
        const box = document.getElementById("fdaiDrawerPanel").getBoundingClientRect();
        const main = document.querySelector(".main-canvas");
        const shade = getComputedStyle(document.getElementById("fdaiDrawerBackdrop")).backgroundColor;
        return { left: box.left, top: box.top, right: innerWidth - box.right, room: innerWidth - parseFloat(getComputedStyle(main).paddingRight), modal: document.getElementById("fdaiDrawerPanel").getAttribute("aria-modal"), clear: shade === "rgba(0, 0, 0, 0)", saved: localStorage.getItem("fdai-drawer-pinned") };
      });
      const row = page.locator(ROWS);
      await row.first().click();
      check("starts over the page", (await look()).modal === "true" && !(await look()).clear, await look());
      check("the button says what it does", (await pin.innerText()) === (lang === "en" ? "Pin" : "핀 고정") && (await pin.getAttribute("aria-pressed")) === "false", await pin.innerText());
      await pin.click();
      const at = await look();
      check("stands beside the page", at.modal === "false" && at.clear && at.right === 0 && at.top >= 40 && Math.abs(at.left - at.room) <= 1 && at.saved === "1", at);
      check("offers to undo it", (await pin.innerText()) === (lang === "en" ? "Unpin" : "핀 해제") && (await pin.getAttribute("aria-pressed")) === "true", await pin.innerText());
      const problems = await drawerProblems(page, { lang, needsNext: true });
      check("a complete panel", problems.length === 0, problems);
      await row.nth(3).click();
      check("the next row opens in it", (await open(page)) && (await page.locator("#fdaiDrawerTitle").innerText()).includes(lang === "en" ? "without records" : "기록이 없는 항목") && (await look()).modal === "false");
      await row.first().focus();
      await page.keyboard.press("Tab");
      check("the keyboard can use the page", await page.evaluate(() => !document.getElementById("fdaiDrawerPanel").contains(document.activeElement)));
      await page.setViewportSize({ width: 1000, height: 900 });
      const narrow = await until(look, (at) => at.modal === "true" && !at.clear);
      check("a narrow window puts it over the page", narrow.modal === "true" && !narrow.clear, narrow);
      await pin.click();
      check("and says why it cannot be pinned", (await page.locator("body").innerText()).includes("1100"));
      await page.setViewportSize({ width: 1440, height: 900 });
      const beside = (at) => at.modal === "false" && at.clear && at.right === 0 && Math.abs(at.left - at.room) <= 1;
      const wide = await until(look, beside);
      check("a wide window pins it again", beside(wide), wide);
      await page.keyboard.press("Escape");
      const docked = () => page.evaluate(() => document.body.classList.contains("has-docked-drawer"));
      check("Escape closes it and gives the room back", !(await until(() => open(page), (is) => !is)) && !(await until(docked, (is) => !is)));
      await page.reload({ waitUntil: "load" });
      await row.first().click();
      check("the choice is remembered", (await look()).modal === "false", await look());
      await pin.click();
      const off = await look();
      check("unpinning goes back over the page", off.modal === "true" && !off.clear && off.saved === "0", off);
    })),
    scene("pinned panel and chat", SAMPLES, {}, async (page, check) => {
      await page.evaluate(() => localStorage.setItem("fdai-drawer-pinned", "1"));
      await page.reload({ waitUntil: "load" });
      await page.locator(ROWS).first().click();
      await page.locator("#fdaiChatTrigger").click();
      check("the chat takes its place", !(await until(() => open(page), (is) => !is)) && (await page.locator("#fdaiChatSidebar").isVisible()));
      await page.waitForTimeout(900);
      check("a refresh does not cover the chat", await page.evaluate(() => window.FdaiParts.drawer.open({ id: "x", title: "x" }) === false && document.getElementById("fdaiDrawerBackdrop").hidden));
    }),
    scene("the same item again", SAMPLES, { height: 500 }, async (page, check) => {
      const top = () => page.evaluate(() => document.querySelector("#fdaiDrawerPanel .drawer-body").scrollTop);
      const draw = (id, more = {}) => page.evaluate(([i, extra]) => window.FdaiParts.drawer.open({
        id: i, title: `항목 ${i}`, summary: "요약", refs: [["기록 번호", "r-1"]], context: { entity_kind: "finding", actor: "Huginn" },
        facts: [["발견한 규칙", "공용 접속 금지"]], sections: Array.from({ length: 12 }, (_, n) => ({ title: `근거 ${n}`, text: "내용" })), ...extra,
      }), [id, more]);
      await draw("a");
      await drawer(page).locator("details").evaluate((d) => { d.open = true; document.querySelector("#fdaiDrawerPanel .drawer-body").scrollTop = 300; });
      await draw("a");
      check("keeps the reading position", (await top()) === 300, await top());
      check("keeps the references open", await drawer(page).locator("details").evaluate((d) => d.open));
      await draw("a", { title: "항목 a의 기록" });
      check("another title under the same id starts at the top", (await top()) === 0, await top());
      await page.evaluate(() => { document.querySelector("#fdaiDrawerPanel .drawer-body").scrollTop = 200; });
      await draw("a", { title: "항목 a의 기록", part: "2" });
      check("another part under the same title starts at the top", (await top()) === 0, await top());
      await page.evaluate(() => { document.querySelector("#fdaiDrawerPanel .drawer-body").scrollTop = 200; });
      await draw("b");
      check("another item starts at the top", (await top()) === 0, await top());
      const told = await page.evaluate(() => {
        let got = null;
        window.fdaiOpenChatWithPrompt = (_p, o) => { got = o.focusContext; };
        document.getElementById("fdaiDrawerAskChat").click();
        return got;
      });
      check("the chat is told about the item", told && told.entity_id === "b" && told.entity_kind === "finding" && told.actor === "Huginn" && told.raw_reason.includes("발견한 규칙: 공용 접속 금지"), told);
    }),
    scene("pinned refresh", SAMPLES, {}, async (page, check) => {
      await page.evaluate(() => localStorage.setItem("fdai-drawer-pinned", "1"));
      await page.reload({ waitUntil: "load" });
      await page.locator(ROWS).nth(3).click();
      const chip = page.locator("#sharedPartsSamples .fp-chip").first();
      await chip.focus();
      await page.evaluate(() => window.FdaiParts.drawer.open({ title: "새 기록", summary: "요약" }));
      check("leaves the focus on the page", await chip.evaluate((c) => document.activeElement === c));
    }),
    scene("pinned beside an older panel", SAMPLES, {}, async (page, check) => {
      await page.evaluate(() => localStorage.setItem("fdai-drawer-pinned", "1"));
      await page.reload({ waitUntil: "load" });
      const shown = () => page.evaluate(() => [!document.getElementById("fdaiDrawerBackdrop").hidden, Boolean(document.querySelector("#fdaiFloatDrawer:not([hidden])")), new URL(location.href).searchParams.get("item")].join());
      await page.evaluate(() => window.FdaiParts.drawer.open({ id: "new", title: "새 창" }, document.body));
      check("the shared panel is open", (await shown()) === "true,false,new", await shown());
      await page.evaluate(() => window.fdaiOpenFloatingDrawer({ itemId: "old", title: "예전 창", userGesture: true }));
      check("the older panel takes its place", (await shown()) === "false,true,old", await shown());
      await page.evaluate(() => window.FdaiParts.drawer.open({ id: "new", title: "새 창" }, document.body));
      check("and gives it back", (await shown()) === "true,false,new", await shown());
    }),
    scene("text from data stays text", SAMPLES, {}, async (page, check) => {
      const seen = await page.evaluate(async () => {
        const evil = (n) => `<img src=x onerror="window.__ran=1"><b class="evil">${n}</b>"'`;
        const bad = "javascript:window.__ran=1";
        const P = window.FdaiParts;
        const view = (load) => ({
          id: evil("id"), title: evil("title"), meta: evil("meta"), badge: { text: evil("badge"), tone: evil("tone") }, summary: evil("summary"), ask: evil("ask"),
          targets: [{ name: evil("name"), type: evil("type"), sub: evil("sub"), icon: bad, href: bad, badge: { text: evil("mark") } }, { name: evil("type only"), type: evil("type") }],
          facts: [[evil("fact"), evil("value")], [evil("gap"), "", evil("why")]],
          sections: [{ title: evil("section"), count: evil("count"), text: evil("text"), link: { label: evil("more"), href: bad }, list: [{ name: evil("row"), onOpen: () => {} }] }, { title: evil("none"), empty: evil("empty") }],
          flow: [{ title: evil("step"), text: evil("step text"), time: evil("time") }],
          next: { text: evil("next"), steps: [evil("do")], links: [{ label: evil("go"), href: bad }, { label: "press", onClick: async () => { throw Object.assign(new Error("x"), { userMessage: evil("toast") }); } }] },
          refs: [[evil("ref"), evil("ref value")]], jump: { label: evil("jump"), href: bad }, context: { actor: evil("actor") }, load,
        });
        P.drawer.open(view(async () => { throw new Error("<b class=evil>failed</b>"); }), document.body);
        await new Promise((r) => setTimeout(r, 100));
        P.drawer.open(view(async () => ({ title: evil("late title"), facts: [[evil("late"), evil("late value")]] })), document.body);
        await new Promise((r) => setTimeout(r, 100));
        Array.from(document.querySelectorAll("#fdaiPartsDrawer .ov-dr-action")).find((b) => b.textContent.includes("press")).click();
        const page_ = document.createElement("div");
        page_.append(P.row({ badge: P.badge(evil("b"), evil("t")), title: evil("t"), sub: evil("s"), end: evil("e"), href: bad }), P.figure({ label: evil("l"), value: evil("v"), note: evil("n"), href: bad }), P.state("error", { title: evil("t"), text: evil("x") }), P.chips({ label: evil("c"), items: [{ key: "a", label: evil("chip") }], active: "a", onChange: () => {} }), P.button({ label: evil("btn"), href: bad, hint: evil("h") }));
        document.body.append(page_);
        await new Promise((r) => setTimeout(r, 300));
        const drawer = document.getElementById("fdaiDrawerPanel");
        return {
          ran: window.__ran === 1,
          made: document.querySelectorAll(".evil, img[src='x'], [onerror]").length,
          links: Array.from(document.querySelectorAll("a[href], img[src]")).filter((a) => /^\s*javascript:/i.test(a.getAttribute("href") || a.getAttribute("src"))).length,
          missing: ["late title", "meta", "badge", "summary", "name", "sub", "mark", "value", "late value", "why", "section", "count", "text", "row", "empty", "step", "time", "next", "do", "ref value"].filter((n) => !drawer.textContent.includes(`<b class="evil">${n}</b>`)),
          toast: document.body.textContent.includes('<b class="evil">toast</b>'),
        };
      });
      check("no markup and no script came out of it", !seen.ran && seen.made === 0 && seen.links === 0, seen);
      check("every value is shown as written", seen.missing.length === 0 && seen.toast, seen);
    }),
    scene("a closed item stays closed", `${COVERAGE}?item=T02`, {}, async (page, check) => {
      await page.waitForFunction(() => !document.getElementById("fdaiDrawerBackdrop").hidden);
      await page.keyboard.press("Escape");
      await page.evaluate(() => window.FdaiParts.drawer.syncLink());
      await page.waitForTimeout(200);
      check("a refresh does not open it again", !(await open(page)));
    }),
    ...["ko", "en"].map((lang) => scene(`coverage rows ${lang}`, COVERAGE, { lang }, async (page, check) => {
      const rows = page.locator("#threatCoverageMatrixBody tr");
      await rows.first().waitFor();
      check("every threat is listed", (await rows.count()) === THREATS.entries.length);
      for (let i = 0; i < THREATS.entries.length; i += 1) {
        const id = await rows.nth(i).getAttribute("data-threat-id");
        const name = await rows.nth(i).locator("td").first().innerText();
        await rows.nth(i).click();
        const problems = await drawerProblems(page, { lang, needsNext: true, expect: [name] });
        check(`${id} opens a complete panel`, problems.length === 0, problems);
        check(`${id} is in the address`, new URL(page.url()).searchParams.get("item") === id, page.url());
        if (i === 0) await page.goBack();
        else await page.keyboard.press("Escape");
        check(`${id} closes`, !(await until(() => open(page), (is) => !is)));
      }
    })),
    scene("coverage link", `${COVERAGE}?item=T02`, {}, async (page, check) => {
      await page.waitForFunction(() => !document.getElementById("fdaiDrawerBackdrop").hidden);
      check("a shared address opens the item", (await page.locator("#fdaiDrawerTitle").innerText()).includes("보안 가시성"));
      check("only one panel is open", await page.evaluate(() => !document.querySelector("#fdaiFloatDrawer:not([hidden]), .is-float-open")));
    }),
  ]);

  await browser.close();
  server.close();
  const failed = checks.filter((c) => !c.ok);
  console.log(JSON.stringify({ status: failed.length ? "failed" : "passed", checks: checks.length, failed }, null, 2));
  return failed.length ? 1 : 0;
}

main().then((code) => process.exit(code));
