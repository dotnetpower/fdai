// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check for the side panes of the full-size chat: shipped templates, scripts and CSS,
// with a fixture for the conversation, status and answer APIs.
//
// Run: node console_rs/tests/chat_side_panes_browser.check.cjs
// Exit codes: 0 = every assertion passed, 1 = an assertion failed, 2 = needs-infrastructure.
// Set FDAI_CHAT_PANE_SHOTS=<dir> to also save screenshots. All data is synthetic.
const assert = require("node:assert/strict");
const path = require("node:path");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");

const HOUR = 3600000;
const iso = (ago) => new Date(Date.now() - ago).toISOString();
const LONG = "공용 네트워크에서 접근할 수 있는 스토리지 계정과 담당자를 알려 주고 우선순위를 정해 줘";
const chat = (id, title, ago, turns) => ({ id, title, display_title: title, updated_at: iso(ago), turn_count: turns, record_kind: "user_session", unread: false, starred: false });
const incident = (id, title, open) => ({
  id, title, display_title: title, display_subtitle: `심각도 높음 · ${open ? "진행 중" : "해결됨"}`, record_kind: "incident_projection",
  unread: open, starred: true, prompt: `${title} 영향 범위를 요약해 줘.`,
});
const SESSIONS = [
  chat("conv-two", "/risks 두 번 물은 대화", 0, 2), chat("conv-long", LONG, 40 * 24 * HOUR, 1),
  ...Array.from({ length: 40 }, (_, i) => chat(`conv-old-${i}`, `지난 질문 ${i + 1}`, (60 + i) * 24 * HOUR, 1)),
  incident("inc-open", "INC-1 · vm-a", true), incident("inc-done", "INC-2 · vm-b", false),
];
const cite = (n) => ({ id: String(n), panel_id: "incidents", item_id: `corr-${n}`, label: `인시던트 현황 INC-${n}`, ref_id: `corr-${n}` });
const turn = (q, cites) => ({
  user_message: q, recorded_at: iso(HOUR), measurement_status: "measured", citations: cites,
  assistant_answer: Array.from({ length: 24 }, (_, i) => `확인한 내용 ${i + 1}번째 문단입니다.`).join("\n\n"),
});
const LINK_ANSWER = "변경은 승인 대기열(`/operations/hil-queue`)을 통해서만 실행됩니다.";
const TURNS = {
  "conv-two": [turn("/risks 첫 번째 질문", [cite(1), cite(2)]), turn("두 번째 질문", [2, 3, 4, 5, 6, 7].map(cite))],
  "conv-long": [turn(LONG, [])],
  "conv-link": [{ ...turn("변경은 어디서 하나요", []), assistant_answer: LINK_ANSWER }],
};
const PULSE = { measurement_status: "measured", azure_resources_total: 1234, open_incidents: 0, hil_pending: null };

async function open(browser, origin, { width = 1440, height = 900, lang = "ko", dark = false, sessions = SESSIONS, id = "conv-two", off = [], answer = "새 답변입니다 [1]." } = {}) {
  const page = await browser.newPage({ viewport: { width, height } });
  page.setDefaultTimeout(7500);
  const state = { sessions, writes: [], errors: [] };
  page.on("pageerror", (e) => state.errors.push(String(e)));
  await page.addInitScript(([l, d, disabledPanels]) => {
    if (disabledPanels.length) Object.defineProperty(window, "__FDAI_V1_STENCIL__", { value: { active: true, disabledPanels }, writable: false });
    localStorage.setItem("fdai-console-browser-prefs", JSON.stringify({ lang: l }));
    if (d) localStorage.setItem("fdai-mockup-theme", "dark");
  }, [lang, dark, off]);
  await page.route("**/readyz", (r) => r.fulfill({ json: { operator_service_reachable: true, db_configured: true } }));
  await page.route("**/api/v1/live/pulse", (r) => r.fulfill({ contentType: "text/event-stream", body: `event: pulse\ndata: ${JSON.stringify(PULSE)}\n\n` }));
  await page.route("**/api/v1/chat/**", (r) => {
    const url = new URL(r.request().url());
    if (r.request().method() !== "GET") {
      state.writes.push(url.pathname);
      const send = (event, data) => `event: ${event}\ndata: ${JSON.stringify(data)}\n\n`;
      state.sessions = [chat("conv-new", "새로 보낸 질문", 0, 1), ...state.sessions];
      return r.fulfill({
        contentType: "text/event-stream",
        body: send("meta", { session_id: "conv-new", measurement_status: "measured" }) + send("delta", { text: answer })
          + send("evidence", { citations: [cite(9)], measurement_status: "measured" })
          + send("done", { answer, session_id: "conv-new", turn_index: 0, measurement_status: "measured" }),
      });
    }
    const m = url.pathname.match(/sessions\/([^/]+)\/turns$/);
    if (m) return r.fulfill({ json: { turns: TURNS[m[1]] || [] } });
    return state.sessions ? r.fulfill({ json: { sessions: state.sessions } }) : r.fulfill({ status: 503, json: {} });
  });
  await page.goto(`${origin}/overview/dashboard?chat=${id}&chat_fs=1`);
  await page.waitForFunction(() => document.querySelector(".chat-hist-row, .chat-hist-empty"));
  if (sessions) await page.waitForFunction(() => document.querySelector("[data-chat-question]"));
  return { page, state };
}

const texts = (page, sel) => page.locator(sel).evaluateAll((els) => els.map((e) => e.textContent.replace(/\s+/g, " ").trim()));
const geometry = (page) => page.evaluate(() => {
  const box = (s) => document.querySelector(s)?.getBoundingClientRect();
  const row = document.querySelector(".chat-hist-row.is-active").getBoundingClientRect();
  const make = box("#chatNewBtn");
  const outside = [...document.querySelectorAll("#chatHistoryPane *, .chat-inspector-pane *")].filter((e) => {
    const r = e.getBoundingClientRect();
    const p = e.closest("#chatHistoryPane, .chat-inspector-pane").getBoundingClientRect();
    return r.width && (r.right > p.right + 1 || r.left < p.left - 1);
  }).length;
  const small = [...document.querySelectorAll("#chatHistoryPane *, .chat-inspector-pane *")]
    .filter((e) => e.childNodes.length && [...e.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim()) && parseFloat(getComputedStyle(e).fontSize) < 12).length;
  return {
    overflow: document.documentElement.scrollWidth - innerWidth, outside, small, answer: box(".chat-main-col").width,
    left: Math.abs(row.left - make.left), right: Math.abs(row.right - make.right),
    paneScrolls: document.getElementById("chatHistoryPane").scrollHeight > document.getElementById("chatHistoryPane").clientHeight + 1,
  };
});

const CHECKS = {
  "the list has date headings, clean titles, and incidents in their own tab": async (browser, origin) => {
    const { page, state } = await open(browser, origin);
    const titles = await texts(page, ".chat-hist-title");
    assert.equal(titles[0], "두 번 물은 대화");
    assert.equal((await texts(page, ".chat-hist-label"))[0], "오늘");
    assert.ok(!titles.some((t) => t.startsWith("INC-")), "no incident among conversations");
    assert.ok(!(await texts(page, ".chat-hist-label")).includes("즐겨찾기"), "a severe incident is not a star");
    assert.deepEqual(await texts(page, "#chatHistoryTabs button"), ["대화42", "운영 기록2"]);
    assert.equal(await page.locator('.chat-hist-item[aria-current="true"]').count(), 1);
    const g = await geometry(page);
    assert.deepEqual([g.overflow, g.outside, g.small, g.paneScrolls], [0, 0, 0, false], JSON.stringify(g));
    assert.ok(g.left <= 1 && g.right <= 1, `rows line up with the button above: ${JSON.stringify(g)}`);
    await page.locator("#chatHistoryList").evaluate((el) => { el.scrollTop = 600; });
    assert.ok(await page.locator("#chatNewBtn").isVisible());
    await page.click('[data-hist-tab="records"]');
    assert.deepEqual(await texts(page, ".chat-hist-label"), ["진행 중인 인시던트", "해결 · 종료된 인시던트"]);
    assert.deepEqual(state.errors, []);
  },
  "an incident prepares a question and sends nothing": async (browser, origin) => {
    const { page, state } = await open(browser, origin);
    await page.click('[data-hist-tab="records"]');
    await page.click('[data-thread-id="inc-open"]');
    await page.waitForFunction(() => document.activeElement?.id === "chatInput");
    assert.equal(await page.inputValue("#chatInput"), "INC-1 · vm-a 영향 범위를 요약해 줘.");
    assert.deepEqual(state.writes, []);
    assert.equal(await page.locator("[data-chat-question]").count(), 0);
  },
  "a star is kept where the chat page keeps it, with the other settings": async (browser, origin) => {
    const { page } = await open(browser, origin);
    await page.evaluate(() => localStorage.setItem("fdai.chat.prefs.v1", JSON.stringify({ mode: "discussion", pinnedIds: [] })));
    const star = page.locator('[data-thread-star="conv-long"]');
    await star.focus();
    await page.keyboard.press("Enter");
    assert.deepEqual(await page.evaluate(() => JSON.parse(localStorage.getItem("fdai.chat.prefs.v1"))), { mode: "discussion", pinnedIds: ["conv-long"] });
    assert.equal((await texts(page, ".chat-hist-label"))[0], "즐겨찾기");
    assert.equal(await star.getAttribute("aria-pressed"), "true");
    assert.ok(await star.evaluate((el) => el === document.activeElement), "the keyboard position stays on the star");
  },
  "the right pane lists the questions and goes to them": async (browser, origin) => {
    const { page } = await open(browser, origin);
    assert.deepEqual(await texts(page, "[data-chat-question] .chat-side-text"), ["첫 번째 질문", "두 번째 질문"]);
    const current = () => page.locator('[data-chat-question][aria-current="true"]').getAttribute("data-chat-question");
    await page.waitForFunction(() => document.querySelector('[data-chat-question="1"]').getAttribute("aria-current") === "true");
    await page.click('[data-chat-question="0"]');
    await page.waitForFunction(() => document.querySelector('[data-chat-question="0"]').getAttribute("aria-current") === "true");
    assert.equal(await current(), "0");
    await page.waitForFunction(() => {
      const y = document.querySelector("#chatTranscript .chat-turn-user").getBoundingClientRect().top - document.getElementById("chatTranscript").getBoundingClientRect().top;
      return y >= 0 && y < 60;
    });
  },
  "sources come latest first, without repeats, and link to the record": async (browser, origin) => {
    const { page } = await open(browser, origin);
    const labels = () => texts(page, ".chat-side-sources .chat-side-text");
    assert.deepEqual(await labels(), [2, 3, 4, 5, 6].map((n) => `인시던트 현황 INC-${n}`));
    assert.match(await page.locator(".chat-side-sources a").first().getAttribute("href"), /incidents.*corr-2/);
    await page.click("[data-chat-sources-more]");
    assert.deepEqual(await labels(), [2, 3, 4, 5, 6, 7, 1].map((n) => `인시던트 현황 INC-${n}`));
  },
  "a figure that was not measured is never shown as zero": async (browser, origin) => {
    const { page } = await open(browser, origin);
    await page.waitForFunction(() => /1,234/.test(document.querySelector(".chat-inspector-pane").textContent));
    assert.deepEqual((await texts(page, ".chat-side-stat strong")), ["1,234", "0", "미측정"]);
    assert.doesNotMatch(await page.locator(".chat-inspector-pane").textContent(), /정책 위반 0건/);
  },
  "a new answer appears in both panes": async (browser, origin) => {
    const { page, state } = await open(browser, origin);
    await page.click("#chatNewBtn");
    assert.equal(await page.locator("[data-chat-question]").count(), 0);
    await page.fill("#chatInput", "새로 보낸 질문");
    await page.keyboard.press("Enter");
    await page.waitForFunction(() => document.querySelector("[data-chat-question]")?.textContent.includes("새로 보낸 질문"));
    await page.waitForFunction(() => document.querySelector(".chat-side-sources")?.textContent.includes("INC-9"));
    await page.waitForFunction(() => document.querySelector(".chat-hist-row.is-active")?.textContent.includes("새로 보낸 질문"));
    assert.equal(state.writes.length, 1);
    assert.deepEqual(state.errors, []);
  },
  "a list that could not be read is not called empty": async (browser, origin) => {
    const { page, state } = await open(browser, origin, { sessions: null });
    assert.match(await page.locator("#chatHistoryList").textContent(), /불러오지 못했습니다/);
    state.sessions = SESSIONS;
    await page.click("[data-chat-list-retry]");
    await page.waitForFunction(() => document.querySelector(".chat-hist-row"));
  },
  "English has no Korean in the labels": async (browser, origin) => {
    const { page } = await open(browser, origin, { lang: "en" });
    const own = await page.evaluate(() => [...document.querySelectorAll(".chat-hist-new, .chat-hist-tabs button, .chat-hist-label, .chat-side-head, .chat-side-stat > span, .chat-side-row > span, .chat-side-note, .chat-side-link, #chatFullscreenToggle")]
      .map((e) => e.textContent.trim()).concat([...document.querySelectorAll(".chat-history-pane [aria-label], .chat-inspector-pane [aria-label], .chat-history-pane [placeholder]")]
        .filter((e) => !e.matches("[data-thread-star], [data-thread-more]")).map((e) => `${e.getAttribute("aria-label")} ${e.getAttribute("placeholder") || ""}`)));
    assert.deepEqual(own.filter((t) => /[가-힣]/.test(t)), []);
  },
  "a narrow window gives the answer room, and the panes can still be opened": async (browser, origin) => {
    const { page } = await open(browser, origin, { width: 993, height: 641 });
    const shown = (sel) => page.locator(sel).isVisible();
    assert.deepEqual([await shown("#chatHistoryPane"), await shown(".chat-inspector-pane")], [true, false]);
    assert.ok((await geometry(page)).answer >= 740);
    await page.click("#chatInspectorToggle");
    assert.ok(await shown(".chat-inspector-pane"));
    await page.click("#chatInspectorToggle");
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.waitForTimeout(150);
    assert.equal(await shown(".chat-inspector-pane"), false, "a pane the operator closed stays closed");
    const phone = (await open(browser, origin, { width: 390, height: 844 })).page;
    assert.deepEqual([await phone.locator("#chatHistoryPane").isVisible(), await phone.locator(".chat-inspector-pane").isVisible()], [false, false]);
    await phone.click("#chatHistoryToggle");
    await phone.click('[data-thread-id="conv-long"]');
    await phone.waitForFunction(() => document.getElementById("chatHistoryPane").hidden);
    assert.equal(await phone.evaluate(() => document.documentElement.scrollWidth - innerWidth), 0);
  },
  "a link to a screen this edition does not have keeps its words in the answer": async (browser, origin) => {
    const sessions = [chat("conv-link", "변경은 어디서 하나요", 0, 1)];
    for (const off of [[], ["hil-queue"]]) {
      const { page } = await open(browser, origin, { sessions, id: "conv-link", off, answer: LINK_ANSWER });
      // The path becomes a link a moment after the answer is drawn.
      const settled = (count) => page.waitForFunction(([links, n]) => [...document.querySelectorAll("p")].filter((p) =>
        /변경은 승인 대기열 ?을 통해서만 실행됩니다/.test(p.innerText.replace(/\s+/g, " ")) && p.querySelectorAll("a").length === links).length === n, [off.length ? 0 : 1, count])
        .then(() => true, () => false);
      const seen = async () => JSON.stringify(await page.locator("p", { hasText: "통해서만" }).evaluateAll((els) => els.map((e) => e.innerText)));
      assert.ok(await settled(1), `stored answer, off=${off}: ${await seen()}`);
      // A streamed answer fades in, so its text is wrapped when the link appears.
      await page.fill("#chatInput", "다시 알려 줘");
      await page.press("#chatInput", "Enter");
      assert.ok(await settled(2), `streamed answer, off=${off}: ${await seen()}`);
    }
  },
  "text contrast is readable in both themes": async (browser, origin) => {
    for (const dark of [false, true]) {
      const { page } = await open(browser, origin, { dark });
      const low = await page.evaluate(() => {
        const ctx = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
        const rgb = (layers) => { ctx.fillStyle = "#fff"; ctx.fillRect(0, 0, 1, 1); layers.forEach((c) => { ctx.fillStyle = c; ctx.fillRect(0, 0, 1, 1); }); return [...ctx.getImageData(0, 0, 1, 1).data].slice(0, 3); };
        const lum = (c) => { const [r, g, b] = c.map((v) => ((v /= 255) <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)); return 0.2126 * r + 0.7152 * g + 0.0722 * b; };
        return [...document.querySelectorAll("#chatHistoryPane *, .chat-inspector-pane *")].filter((e) => [...e.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim())).map((e) => {
          const layers = [];
          for (let n = e; n; n = n.parentElement) layers.unshift(getComputedStyle(n).backgroundColor);
          const [a, b] = [lum(rgb([...layers, getComputedStyle(e).color])), lum(rgb(layers))].sort((x, y) => y - x);
          return [Math.round(((a + 0.05) / (b + 0.05)) * 100) / 100, e.className, e.textContent.trim().slice(0, 20)];
        }).filter(([r]) => r < 4.5);
      });
      assert.deepEqual(low, [], dark ? "dark" : "light");
      if (process.env.FDAI_CHAT_PANE_SHOTS) await page.screenshot({ path: path.join(process.env.FDAI_CHAT_PANE_SHOTS, `chat-panes-${dark ? "dark" : "light"}.png`) });
    }
  },
};

(async () => {
  const playwright = loadPlaywright();
  if (!playwright) { console.log("needs-infrastructure: Playwright is not installed"); process.exit(2); }
  let browser;
  try { browser = await playwright.chromium.launch(); } catch (e) { console.log(`needs-infrastructure: ${String(e).split("\n")[0]}`); process.exit(2); }
  const server = await startServer({ runtimeAssets: true });
  const origin = `http://127.0.0.1:${server.address().port}`;
  let failed = 0;
  for (const [name, check] of Object.entries(CHECKS)) {
    const context = { newPage: async (o) => (await browser.newContext(o)).newPage() };
    try { await check(context, origin); console.log(`passed: ${name}`); } catch (e) { failed += 1; console.log(`failed: ${name}\n  ${String(e.message).slice(0, 700)}`); }
  }
  await browser.close();
  server.close();
  server.closeAllConnections?.();
  console.log(failed ? `${failed} failed` : `all ${Object.keys(CHECKS).length} passed`);
  process.exit(failed ? 1 : 0);
})();
