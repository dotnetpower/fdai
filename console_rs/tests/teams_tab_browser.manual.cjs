// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check of the chat inside Microsoft Teams, with a stand-in for Teams and for the sign-in.
//   NODE_PATH=<playwright> node console_rs/tests/teams_tab_browser.manual.cjs <Console with FDAI_CONSOLE_TEAMS_TAB on> [folder for pictures]
// CI does not run it, because it needs a running Console. The unit tests in teams_tab.rs cover who may frame a page.
// Pages at https://teams.microsoft.com are answered here, so nothing reaches Microsoft. The Console gets an
// https address in the browser, because the Teams library opens no other.
const assert = require("node:assert");
const { chromium } = require("playwright");

const [home, folder] = process.argv.slice(2);
const APP = "https://console.example.com";
if (!home) { console.error("Name the address of a Console."); process.exit(2); }

// Answers the messages of the Teams library the way Teams does.
const HOST = (path, theme, locale) => `<!doctype html><title>host</title><style>body{margin:0}iframe{border:0;width:100vw;height:100vh}</style>
<iframe id="tab" src="${APP}${path}"></iframe><script>
let popup, asked;
addEventListener("message", (event) => {
  const { id, uuid, uuidAsString, func, args } = event.data || {};
  const answer = (to, origin, call, values) => to.postMessage({ ...call, args: values }, origin);
  const call = { id, uuid, uuidAsString };
  const reply = (values) => answer(event.source, event.origin, call, values);
  const inPopup = event.source === popup;
  if (func === "initialize") reply([inPopup ? "authentication" : "content", "web", JSON.stringify({ apiVersion: 4, supports: {} }), "2.60.0"]);
  if (func === "getContext") reply([{ theme: "${theme}", locale: "${locale}", hostClientType: "web" }]);
  // Teams opens the sign-in window itself and passes on what that window reports.
  if (func === "authentication.authenticate") {
    asked = { source: event.source, origin: event.origin, call };
    popup = open(args[0], "_blank", "width=" + args[1] + ",height=" + args[2]);
  }
  if (func === "authentication.authenticate.success" && inPopup) {
    popup.close();
    answer(asked.source, asked.origin, asked.call, [true, args[0]]);
  }
});</script>`;

(async () => {
  // Chrome asks before a public page may show an address of this computer; the check is about FDAI's own rules.
  const browser = await chromium.launch({ args: ["--disable-features=LocalNetworkAccessChecks,BlockInsecurePrivateNetworkRequests"] });
  async function open(site, path, { theme = "default", locale = "ko-kr", browserLocale = "ko-KR", session = "real", viewport = { width: 1100, height: 760 } } = {}) {
    const context = await browser.newContext({ viewport, locale: browserLocale });
    const state = { session };
    await context.route(/^https:/, async (route) => {
      const url = new URL(route.request().url());
      if (url.origin === site) return route.fulfill({ contentType: "text/html", body: HOST(path, theme, locale) });
      // A live stream never ends, so it cannot pass through here.
      if (url.origin !== APP || (route.request().headers().accept || "").includes("event-stream")) return route.abort();
      const response = await route.fetch({ url: home + url.pathname + url.search, headers: { ...route.request().headers(), host: new URL(home).host }, maxRedirects: 0 }).catch(() => null);
      return response ? route.fulfill({ response }).catch(() => {}) : route.abort().catch(() => {});
    });
    await context.route("**/api/v1/auth/self", (route) => {
      if (state.session === "real") return route.fallback();
      if (state.session === "out") return route.fulfill({ status: 403, headers: { "x-ms-middleware-request-id": "1" }, body: "" });
      return route.fulfill({ json: { authenticated: true, can_access_console: state.session === "in" } });
    });
    await context.route("**/.auth/login/**", (route) => {
      if (state.afterSignIn) state.session = state.afterSignIn;
      const back = new URL(route.request().url()).searchParams.get("post_login_redirect_uri");
      return route.fulfill({ contentType: "text/html", body: `<script>location.replace(${JSON.stringify(APP + back)})</script>` });
    });
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (error) => errors.push(String(error)));
    await page.goto(`${site}/host`);
    const frame = () => page.frames().find((f) => f !== page.mainFrame());
    return { page, context, frame, state, errors, close: () => context.close() };
  }
  const picture = (tab, name) => (folder ? tab.page.screenshot({ path: `${folder}/${name}.png` }) : null);
  const until = async (test, what) => {
    for (let i = 0; i < 100; i += 1) {
      if (await Promise.resolve().then(test).catch(() => false)) return;
      await new Promise((done) => setTimeout(done, 150));
    }
    assert.fail(what);
  };
  const text = (tab) => tab.frame().locator("#tt").innerText();
  const at = (tab, path) => () => tab.frame() && new URL(tab.frame().url()).pathname === path;
  const TEAMS = "https://teams.microsoft.com";

  {
    const headers = async (path) => (await fetch(home + path, { redirect: "manual" })).headers;
    for (const path of ["/teams", "/chat"]) {
      const got = await headers(path);
      assert.equal(got.get("x-frame-options"), null, path);
      assert.match(got.get("content-security-policy"), /frame-ancestors 'self' https:\/\/teams\.microsoft\.com https:\/\/\*\.teams\.microsoft\.com https:\/\/\*\.cloud\.microsoft$/);
    }
    for (const path of ["/overview/dashboard", "/operations/hil-queue", "/settings/runtime", "/setup/logs"]) {
      const got = await headers(path);
      assert.equal(got.get("x-frame-options"), "SAMEORIGIN", path);
      assert.match(got.get("content-security-policy") || "", /frame-ancestors 'self'$/, path);
    }
    console.log("ok  only the start page and the chat allow Teams");
  }
  {
    for (const path of ["/teams", "/chat"]) {
      const tab = await open("https://other.example.com", path);
      await tab.page.waitForTimeout(1200);
      assert.ok(!(await tab.frame().locator("body").innerHTML().catch(() => "")).match(/id="(tt|fdaiShellRoot)"/), `${path} opened in another site`);
      await tab.close();
    }
    const other = await open(TEAMS, "/overview/dashboard");
    await other.page.waitForTimeout(1200);
    assert.equal(await other.frame().locator("#fdaiShellRoot").count().catch(() => 0), 0, "Teams framed another page");
    await other.close();
    console.log("ok  another site cannot show the chat, and Teams cannot show another page");
  }
  for (const [name, options] of [["pc", { theme: "dark" }], ["phone-en", { locale: "en-us", browserLocale: "en-US", viewport: { width: 390, height: 780 } }]]) {
    const tab = await open(TEAMS, "/teams", options);
    await until(at(tab, "/chat"), "a signed-in person sees the chat");
    const frame = tab.frame();
    await frame.waitForLoadState("load");
    await tab.page.waitForTimeout(2500);
    for (const hidden of ["#fdaiTopbar", "#fdaiRail"]) assert.equal(await frame.locator(hidden).isVisible(), false, hidden);
    const seen = await frame.evaluate(() => ({
      lang: document.documentElement.lang, theme: document.documentElement.getAttribute("data-theme"),
      wide: document.documentElement.scrollWidth - document.documentElement.clientWidth,
      box: (({ top, bottom }) => [Math.round(top), Math.round(innerHeight - bottom)])(document.querySelector(".cd-workspace").getBoundingClientRect())
    }));
    assert.equal(seen.lang, name === "pc" ? "ko" : "en");
    assert.equal(seen.theme === "dark", name === "pc");
    assert.ok(seen.wide <= 0, `${name} is ${seen.wide}px too wide`);
    assert.deepEqual(seen.box, [0, 0], "the chat fills the frame");
    await picture(tab, `teams-chat-${name}`);
    // A link and a button to another page both open a new window, and the chat stays.
    for (const go of ["const a = document.createElement('a'); a.href = '/overview/dashboard'; document.body.append(a); a.click()", "location.assign('/overview/dashboard')"]) {
      const [opened] = await Promise.all([tab.context.waitForEvent("page"), frame.evaluate(go)]);
      await until(() => new URL(opened.url()).pathname === "/overview/dashboard", "the other page opens outside");
      await opened.close();
      assert.ok(at(tab, "/chat")(), "the chat stays");
    }
    assert.deepEqual(tab.errors, []);
    await tab.close();
    console.log(`ok  the chat fills Teams (${name}), and other pages open outside`);
  }
  {
    const tab = await open(TEAMS, "/teams", { session: "out" });
    await until(async () => (await text(tab)).includes("FDAI 채팅"), "the sign-in is offered");
    await picture(tab, "teams-sign-in");
    tab.state.afterSignIn = "in";
    await tab.frame().getByRole("button", { name: "Microsoft 계정으로 로그인" }).click();
    await until(at(tab, "/chat"), "the chat opens after the sign-in");
    // A second sign-in from the chat starts on the start page again.
    await until(() => tab.frame().evaluate(() => document.readyState === "complete").catch(() => false), "the chat is loaded");
    const again = tab.page.waitForEvent("framenavigated", (frame) => new URL(frame.url()).pathname === "/teams");
    await tab.frame().evaluate(() => { const a = document.createElement("a"); a.href = "/.auth/login/aad"; document.body.append(a); a.click(); });
    await again;
    await tab.close();
    console.log("ok  the sign-in runs in its own window and the chat follows");
  }
  {
    const tab = await open(TEAMS, "/teams", { session: "out" });
    await until(async () => (await text(tab)).includes("FDAI 채팅"), "the sign-in is offered");
    await tab.frame().getByRole("button", { name: "Microsoft 계정으로 로그인" }).click();
    await until(async () => (await text(tab)).includes("Teams 안에서 열 수 없습니다"), "a blocked cookie is explained");
    await picture(tab, "teams-blocked");
    const [opened] = await Promise.all([tab.context.waitForEvent("page"), tab.frame().getByRole("button", { name: "새 창에서 채팅 열기" }).click()]);
    await until(() => new URL(opened.url()).pathname === "/chat", "the chat opens in a new window");
    await tab.close();
    console.log("ok  a browser that blocks the sign-in gets a new window");
  }
  {
    // A Korean browser opens in Korean although Teams is in English, and a choice stays.
    const tab = await open(TEAMS, "/teams", { locale: "en-us", session: "out" });
    const lang = () => tab.frame().evaluate(() => document.documentElement.lang);
    await until(async () => (await text(tab)).includes("FDAI 채팅"), "a Korean browser starts in Korean");
    await tab.frame().getByRole("button", { name: "English" }).click();
    await until(async () => (await text(tab)).includes("Sign in with your work account"), "the start page changes its language");
    tab.state.session = "in";
    await tab.page.reload();
    await until(at(tab, "/chat"), "the chat opens");
    const button = () => tab.frame().locator("#cdTeamsLanguage");
    await until(async () => (await button().innerText()) === "한국어" && (await lang()) === "en", "the chat keeps the chosen language");
    await button().click();
    await until(async () => (await button().innerText()) === "English" && (await lang()) === "ko", "the chat changes its language");
    assert.ok(!tab.frame().url().includes("lang="), "the address names no language any more");
    await tab.page.reload();
    await until(async () => at(tab, "/chat")() && (await button().innerText()) === "English", "the last choice stays");
    assert.deepEqual(tab.errors, []);
    await tab.close();
    console.log("ok  the language follows the browser, changes by one click, and stays");
  }
  {
    const tab = await open(TEAMS, "/teams", { session: "no_role" });
    await until(async () => (await text(tab)).includes("콘솔 권한이 없습니다"), "a missing role is explained");
    await tab.close();
    const page = await browser.newPage();
    await page.goto(`${home}/teams`);
    await page.waitForURL(`${home}/chat`);
    assert.equal(await page.locator("#fdaiTopbar").isVisible(), true, "outside Teams the Console keeps its menu");
    await page.close();
    console.log("ok  a person without a role is told, and outside Teams the normal chat opens");
  }
  await browser.close();
})().catch((error) => { console.error(error); process.exit(1); });
