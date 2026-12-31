// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* "One Look" of .github/skills/console-ui-ux/SKILL.md, measured on every screen of both editions as it is drawn.
   A screen that places a button of its own size, a second refresh, or a date of its own form fails here.

   node console_rs/tests/screen_standard_browser.check.cjs
     --data http://127.0.0.1:5290   real answers, read only, instead of the invented ones
     --screen incidents,audit       these only
     --theme dark --lang en         the other theme and language
     --out DIR                      a picture of each screen (private with --data: never commit or publish) */

const fs = require("node:fs");
const path = require("node:path");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");
const { answers, invented, options, SECOND_ROUND, STREAM } = require("./lite_drawers_browser.check.cjs");
const { TEXT } = require("./look_scale.cjs");

const AT_ONCE = 5;
// The sample pages show every state on purpose, and the chat has a layout of its own.
const SAMPLES = /^\/labs\/components-/;
const CHAT = /^\/chat$/;
// 13 px of a <kbd> or <code> sample can be drawn by the browser itself.
const NAMES = {
  header: "page header: status, subscription, refresh, question, 32 px",
  field: "field: 32 px, corner 6",
  button: "button: 32 px, 28 in a table row, corner 6",
  text: `text sizes: ${TEXT.join(", ")}`,
  badge: "badge: no border, corner 4",
  tabs: "page tabs: underlined",
  time: "time: written by window.fdaiTime, lists without seconds",
  wait: "nothing waits for ever, and waiting is a skeleton instead of words",
  wide: "no sideways scrolling",
  touch: "phone: 44 px to press, 36 in a table row",
  refresh: "the header refresh reads again",
  keys: "tabs: one stop for the Tab key, arrow keys choose the neighbour and keep the focus",
  toast: "one message after an action, at one place",
  failure: "a screen without an answer says so in the shared way and in plain words",
};

/** Runs in the page. Gives [rule, what was found] for each difference. */
function measure({ text, phone, isChat }) {
  const found = [];
  const say = (rule, node, got) => found.push([rule, `${got} · ${(node.id ? `#${node.id}` : String(node.className?.baseVal ?? node.className).slice(0, 40))} "${(node.getAttribute("aria-label") || node.placeholder || node.textContent || "").trim().replace(/\s+/g, " ").slice(0, 40)}"`]);
  const seen = (e) => e.getClientRects().length && e.checkVisibility({ visibilityProperty: true, opacityProperty: true });
  const all = (q, root = document.querySelector("main") || document.body) => [...root.querySelectorAll(q)].filter(seen);
  const high = (e) => Math.round(e.getBoundingClientRect().height);
  const corner = (e) => getComputedStyle(e).borderTopLeftRadius;
  if (document.documentElement.scrollWidth > innerWidth) say("wide", document.body, `${document.documentElement.scrollWidth} px in ${innerWidth}`);
  if (isChat) return found;

  const head = all(".content-wrap > .page-head")[0];
  const parts = head ? ["select[data-sub-filter]", "[data-page-refresh]", "[data-action-surface='chat']"].flatMap((q) => all(q, head)) : [];
  if (!head) say("header", document.body, "missing");
  else {
    if (all("[data-page-refresh]", head).length !== 1) say("header", head, `${all("[data-page-refresh]", head).length} refresh buttons`);
    parts.forEach((part, i) => {
      if (!phone && high(part) !== 32) say("header", part, `${high(part)} px high`);
      if (!phone && i && part.getBoundingClientRect().x < parts[i - 1].getBoundingClientRect().x) say("header", part, "in another order");
    });
  }
  const fields = all("input:not([type=checkbox], [type=radio], [type=range], [type=file], [type=color], [type=hidden]), select:not([multiple], [size])");
  const buttons = all(".cs-btn").filter((b) => !b.closest("[data-own-size]"));
  for (const f of fields) {
    if (f.closest("[data-own-size]")) continue;
    if (phone ? high(f) < 44 : high(f) !== 32) say(phone ? "touch" : "field", f, `${high(f)} px high`);
    if (corner(f) !== "6px") say("field", f, `corner ${corner(f)}`);
  }
  for (const b of buttons) {
    const inRow = Boolean(b.closest("td"));
    if (phone ? high(b) < (inRow ? 36 : 44) : high(b) !== 32 && !(inRow && high(b) === 28) && b.textContent.trim().length < 30) say(phone ? "touch" : "button", b, `${high(b)} px high`);
    if (corner(b) !== "6px") say("button", b, `corner ${corner(b)}`);
  }
  for (const e of all(".panel-view *")) {
    if (e.closest("svg, [data-own-size]") || ![...e.childNodes].some((n) => n.nodeType === 3 && n.data.trim())) continue;
    const size = getComputedStyle(e).fontSize;
    if (size !== "0px" && !text.includes(parseFloat(size))) say("text", e, size);
  }
  for (const b of all(".cs-badge, .fp-badge")) {
    const s = getComputedStyle(b);
    if (s.borderTopLeftRadius !== "4px" || (parseFloat(s.borderTopWidth) && s.borderTopColor !== "rgba(0, 0, 0, 0)")) say("badge", b, `corner ${s.borderTopLeftRadius}, border ${s.borderTopWidth}`);
  }
  for (const tab of all(".fp-tabs > button, .ops-tabs > button, .cs-subtabs > button")) {
    const s = getComputedStyle(tab);
    if (s.borderBottomWidth !== "2px" || s.borderRadius !== "0px") say("tabs", tab, "drawn in another way");
  }
  for (const w of all(".panel-view [data-wait]")) say("wait", w.parentElement, "still a skeleton after everything was read");
  for (const e of all(".panel-view *")) {
    if (!e.children.length && !e.closest("option, [role=status]") && /불러오는 중|조회 중|^Loading/.test(e.textContent) && !e.hasAttribute("data-wait")) say("wait", e, "words");
  }
  const words = document.createTreeWalker(document.querySelector("main") || document.body, NodeFilter.SHOW_TEXT);
  const OTHER = /\b20\d\d\. ?\d{1,2}\. ?\d|\b\d{1,2}[/-]\d{1,2} \d{2}:\d{2}|(?:오전|오후) ?\d|\d \bKST\b|\b\d{1,2}:\d{2}(?::\d{2})? [AP]M\b|T\d{2}:\d{2}:\d{2}/;
  const SECONDS = /(?:\d월 \d{1,2}일|[A-Z][a-z]{2} \d{1,2}(?:, \d{4})?,?) \d{2}:\d{2}:\d{2}/;
  for (let n = words.nextNode(); n; n = words.nextNode()) {
    const e = n.parentElement;
    if (!e || !seen(e) || e.closest("code, pre, [data-raw], svg, option")) continue;
    if (OTHER.test(n.data)) say("time", e, n.data.trim().slice(0, 60));
    else if (e.closest("td, .fp-list, .fp-row, li") && SECONDS.test(n.data)) say("time", e, `seconds in a list: ${n.data.trim().slice(0, 60)}`);
  }
  return found;
}

/** Presses the arrow key in each row of tabs. The chosen tab changes, and the focus stays on it. */
async function checkKeys(page) {
  const found = [];
  const rows = await page.evaluate(() => {
    const main = document.querySelector("main") || document.body;
    const named = [...main.querySelectorAll("[role=tablist]")].filter((e) => e.getClientRects().length && e.checkVisibility());
    return named.map((e, i) => { e.dataset.checkTabs = i; return e.id || e.getAttribute("aria-label") || e.className; });
  });
  // Data that arrives between two steps draws the row again. The second try is then the real one.
  for (let i = 0, again = 0; i < rows.length; i += 1) {
    await page.evaluate((n) => document.querySelector(`[data-check-tabs="${n}"]`)?.querySelector("[role=tab]")?.focus(), i);
    const from = await page.evaluate((n) => {
      const list = document.querySelector(`[data-check-tabs="${n}"]`);
      const tabs = list ? [...list.querySelectorAll("[role=tab]")].filter((e) => e.getClientRects().length && !e.disabled) : [];
      if (tabs.length < 2) return null;
      (tabs.find((e) => e.getAttribute("aria-selected") === "true") || tabs[0]).focus();
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab" }));
      return { at: tabs.indexOf(document.activeElement), last: tabs.length - 1, stops: tabs.filter((e) => e.tabIndex >= 0).length, upright: list.getAttribute("aria-orientation") === "vertical" };
    }, i);
    if (!from) continue;
    const back = from.at === from.last;
    await page.keyboard.press(from.upright ? (back ? "ArrowUp" : "ArrowDown") : (back ? "ArrowLeft" : "ArrowRight"));
    const want = from.at + (back ? -1 : 1);
    const to = () => page.evaluate(() => {
      const tab = document.activeElement?.closest("[role=tab]");
      const tabs = tab ? [...tab.closest("[role=tablist]").querySelectorAll("[role=tab]")].filter((e) => e.getClientRects().length && !e.disabled) : [];
      return tab?.getAttribute("aria-selected") === "true" ? tabs.indexOf(tab) : -1;
    });
    for (let n = 0; n < 15 && await to() !== want; n += 1) await page.waitForTimeout(50);
    const got = await to();
    if (got !== want && !again) { again = 1; i -= 1; await page.waitForTimeout(800); continue; }
    again = 0;
    if (got !== want || from.stops !== 1) found.push(["keys", `${rows[i]}: tab ${from.at} to ${got}, ${from.stops} stops`]);
  }
  return found;
}

async function check(browser, screen, { origin, answer, theme, lang, out }) {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, locale: lang === "en" ? "en-US" : "ko-KR", colorScheme: theme, reducedMotion: "reduce", serviceWorkers: "block" });
  const found = [];
  try {
    await context.addInitScript((t) => localStorage.setItem("fdai-mockup-theme", t), theme);
    const page = await context.newPage();
    page.setDefaultTimeout(20000);
    let asked = 0;
    page.on("pageerror", (error) => found.push(["script", error.message.slice(0, 160)]));
    await context.route("**/*", async (route) => {
      const url = new URL(route.request().url());
      if (route.request().method() !== "GET") return route.abort();
      if (!url.pathname.startsWith("/api/")) return route.continue();
      asked += 1;
      if (STREAM.test(url.pathname)) return route.fulfill({ status: 200, contentType: "text/event-stream", body: ": ready\n\n" });
      const got = await answer(route.request().url());
      const body = url.pathname === "/api/v1/settings/general" ? String(got.body).replace(/"locale":\s*"\w+"/g, `"locale":"${lang}"`) : got.body;
      return route.fulfill({ status: got.status, contentType: got.contentType, body }).catch(() => {});
    });
    await page.goto(origin + screen, { waitUntil: "load" });
    const quiet = () => page.waitForLoadState("networkidle", { timeout: 12000 }).catch(() => {});
    await quiet();
    await page.waitForTimeout(700);
    const isChat = CHAT.test(screen);
    found.push(...await page.evaluate(measure, { text: TEXT, phone: false, isChat }));
    const name = screen.replace(/^\//, "").replace(/\W+/g, "-");
    if (out) await page.screenshot({ path: path.join(out, `${name}.png`) });
    if (!isChat) {
      const before = asked;
      await page.locator("[data-page-refresh]").first().click({ timeout: 4000 }).catch((e) => found.push(["refresh", e.message.split("\n")[0]]));
      for (let i = 0; i < 30 && asked === before; i += 1) await page.waitForTimeout(100);
      if (asked === before) found.push(["refresh", "no request after pressing it"]);
      await quiet();
      found.push(...await page.evaluate(() => {
        const shown = [...document.querySelectorAll("[class*=toast]:not(.cs-job-toast, .cs-job-toast *)")].filter((e) => e.checkVisibility({ opacityProperty: true }) && e.getClientRects().length && e.textContent.trim());
        return shown.length > 1 || shown.some((e) => e.id !== "fdaiToast") ? [["toast", shown.map((e) => e.id || e.className).join(", ")]] : [];
      }));
      found.push(...await checkKeys(page));
      await page.goto(origin + screen, { waitUntil: "load" });
      await quiet();
    }
    await page.setViewportSize({ width: 390, height: 844 });
    await page.waitForTimeout(500);
    found.push(...await page.evaluate(measure, { text: TEXT, phone: true, isChat }));
    if (out) await page.screenshot({ path: path.join(out, `${name}-phone.png`) });
  } catch (error) {
    found.push(["open", String(error.message).split("\n")[0]]);
  } finally {
    await context.close();
  }
  return found;
}

/** Runs in the page after every request has failed. */
function measureFailure() {
  const found = [];
  const seen = (e) => e.checkVisibility({ visibilityProperty: true, opacityProperty: true });
  const main = document.querySelector("main") || document.body;
  const text = (e) => e.textContent.trim().replace(/\s+/g, " ").slice(0, 80);
  const says = [...main.querySelectorAll(".fs-problem, .fp-state")].filter(seen);
  if (!says.some((e) => /못했습니다|않았습니다|없습니다|멈췄습니다|not|cannot|too long/i.test(e.textContent)) && !/불러오지 못했습니다|could not (?:be )?load/i.test(main.innerText)) found.push(["failure", "nothing tells that the read failed"]);
  if (main.querySelectorAll(".fs-problem").length > 1) found.push(["failure", "more than one line above the screen"]);
  for (const b of main.querySelectorAll(".page-head-actions .cs-badge")) {
    if (seen(b) && /^(실시간|연결 확인 중|Live|Checking)$/.test(text(b))) found.push(["failure", `the header still says "${text(b)}"`]);
  }
  const words = document.createTreeWalker(main, NodeFilter.SHOW_TEXT);
  for (let n = words.nextNode(); n; n = words.nextNode()) {
    const e = n.parentElement;
    if (!e || !seen(e) || e.closest("code, pre, svg, option, [data-raw]")) continue;
    if (/HTTP ?\d|http_\d|백엔드|원장|PostgreSQL|not-measured|unavailable|unreachable|미연결|오프라인(?! 설치)|\b50\d\b(?!건| or more)/.test(n.data)) found.push(["failure", `for engineers: ${n.data.trim().slice(0, 80)}`]);
  }
  return found;
}

async function checkFailure(browser, screen, { origin, theme, lang, out }) {
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, locale: lang === "en" ? "en-US" : "ko-KR", colorScheme: theme, reducedMotion: "reduce", serviceWorkers: "block" });
  try {
    await page.route("**/api/**", (route) => (route.request().url().includes("/settings/general")
      ? route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify({ locale: lang, data: { locale: lang } }) })
      : route.fulfill({ status: 503, contentType: "application/json", body: '{"error":"unavailable"}' })));
    await page.goto(origin + screen, { waitUntil: "load" });
    // Some screens ask a second time before they give up.
    let found = [["failure", "not checked"]];
    for (let i = 0; i < 12 && found.length; i += 1) {
      await page.waitForTimeout(500);
      found = await page.evaluate(measureFailure);
    }
    if (out) await page.screenshot({ path: path.join(out, `${screen.replace(/^\//, "").replace(/\W+/g, "-")}-failed.png`) });
    return found;
  } catch (error) {
    return [["open", String(error.message).split("\n")[0]]];
  } finally {
    await page.close();
  }
}

async function run(argv) {
  const [lite, second] = [options(argv), options(argv, SECOND_ROUND)];
  const read = (name, fallback) => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : fallback);
  // Reached from other screens, without a place of its own in the menu.
  const more = !argv.includes("--screen") || /deliberations/.test(read("--screen", "")) ? [["/agents/deliberations", null]] : [];
  const work = [[lite, false], [second, true]].flatMap(([set]) => set.screens.filter((s) => !s.includes("?") && !SAMPLES.test(s)).map((screen) => [screen, lite.data ? null : set.answers])).concat(more);
  const sources = new Map();
  const answerOf = (file) => {
    const key = file || lite.data;
    if (!sources.has(key)) sources.set(key, file ? invented(file) : answers(lite.data));
    return sources.get(key);
  };
  const out = read("--out", "");
  if (out) fs.mkdirSync(out, { recursive: true });
  const server = await startServer({ runtimeAssets: true });
  const origin = `http://127.0.0.1:${server.address().port}`;
  const browser = await loadPlaywright().chromium.launch();
  const results = new Map(work.map(([screen]) => [screen, []]));
  // Every screen is seen twice: with answers, and when nothing answers.
  const queue = [...work.map((w) => [...w, false]), ...work.filter(([screen]) => !CHAT.test(screen)).map((w) => [...w, true])];
  await Promise.all(Array.from({ length: AT_ONCE }, async () => {
    for (let next = queue.shift(); next; next = queue.shift()) {
      const at = { origin, answer: answerOf(next[1]), theme: read("--theme", "light"), lang: read("--lang", "ko"), out };
      results.get(next[0]).push(...await (next[2] ? checkFailure : check)(browser, next[0], at));
    }
  }));
  await browser.close();
  server.closeAllConnections();
  server.close();
  let bad = 0;
  for (const [screen, found] of results) {
    const lines = [...new Set(found.map(([rule, got]) => `  ${NAMES[rule] || rule}: ${got}`))];
    if (!lines.length) continue;
    bad += 1;
    console.log(`${screen}\n${lines.slice(0, 12).join("\n")}${lines.length > 12 ? `\n  and ${lines.length - 12} more` : ""}`);
  }
  console.log(`${results.size - bad} of ${results.size} screens have the one look`);
  return bad ? 1 : 0;
}

module.exports = { run };
if (require.main === module) run(process.argv.slice(2)).then((code) => process.exit(code), (error) => { console.error(error); process.exit(2); });
