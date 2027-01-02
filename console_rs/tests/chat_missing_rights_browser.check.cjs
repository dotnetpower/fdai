// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check of the card for a missing right and of the sign-in that a person lends for one question.
// The chat engine, the styles and the setup window are the shipped ones. Azure and Microsoft are stand-ins.
//
// Run: node console_rs/tests/chat_missing_rights_browser.check.cjs [folder for pictures]. Exit codes: 0 = passed, 1 = failed.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { loadPlaywright } = require("./detail_panel_browser.check.cjs");

const read = (name) => fs.readFileSync(path.join(__dirname, "..", name), "utf8");
const ENGINE = read("assets/js/fdai-chat-engine.js").split("\n").map((line) => {
  const part = line.trim().match(/^\/\* @include:\s*(\S+)\s*\*\/$/);
  return part ? read(`assets/${part[1]}`) : line;
}).join("\n");
const SETUP = read("templates/setup/logs.html").replace("/*FDAI_SETUP_STYLE*/", () => read("templates/setup/logs.css"))
  .replace("/*FDAI_SETUP_SCRIPT*/", () => ["budget.js", "defender.js", "policy.js", "access.js", "software.js", "logs.js"].map((name) => read(`templates/setup/${name}`)).join(""));
const HOME = "https://console.example.com";
const QUESTION = "vm-1의 CPU 추세를 알려줘";
const PICTURES = process.argv[2];

const need = (more = {}) => ({
  key: "k1", role: "Monitoring Reader", lendable: true, is_person: false, settling: false, account: "id-fdai-core", command: "az role assignment create --role example",
  effect: { ko: "지표를 읽습니다", en: "Reads metrics" }, place: { ko: "리소스 그룹 rg-shop", en: "Resource group rg-shop" }, ...more,
});
const chatPage = (lang, theme) => `<!doctype html><html lang="${lang}" data-theme="${theme}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width">
<link rel="stylesheet" href="/assets/fdai-console-shared.css"></head><body><div class="chat-sidebar is-fullscreen" style="position:static;display:block;transform:none;width:100%;height:auto">
<div id="box" class="chat-transcript"><div id="inner" class="chat-transcript-inner"></div></div></div><script src="/assets/fdai-chat-engine.js"></script><script>
window.opened = [];
window.fdaiAccessGaps = { refresh: async () => {}, missing: () => [{ key: "k1" }], openRow: (row) => window.opened.push(row.key) };
window.ask = (message) => window.fdaiChatEngine.streamTurn({ message, transcriptEl: document.getElementById("inner"), scrollerEl: document.getElementById("box"), onQuickAsk: window.ask });
</script></body></html>`;

async function open(browser, { lang = "ko", theme = "light", width = 1000, insights, login = "good", app = true }) {
  const context = await browser.newContext({ viewport: { width, height: 900 }, deviceScaleFactor: 1 });
  await context.addInitScript((value) => { try { localStorage.setItem("fdai.locale", value); } catch (_e) { /* not this page */ } }, lang);
  // The scenarios run side by side and share one clipboard, so each page keeps its own copy.
  await context.addInitScript(() => Object.defineProperty(navigator, "clipboard", { value: { writeText: async (text) => { window.copied = text; } } }));
  context.setDefaultTimeout(10000);
  const asked = [], errors = [];
  context.on("page", (page) => page.on("pageerror", (error) => errors.push(String(error))));
  await context.route("**/*", (route) => {
    const request = route.request(), url = new URL(request.url()), cors = { "access-control-allow-origin": "*", "access-control-allow-headers": "*" };
    if (url.host === "login.microsoftonline.com") {
      if (url.pathname.endsWith("/token")) return route.fulfill({ headers: cors, json: { access_token: "LENT-TOKEN", id_token: `x.${Buffer.from('{"preferred_username":"admin@example.com"}').toString("base64url")}.y` } });
      const answer = login === "good" ? "code=CODE" : "error=access_denied&error_description=AADSTS65001";
      return route.fulfill({ contentType: "text/html", body: `<script>location = "${url.searchParams.get("redirect_uri")}#${answer}&state=${url.searchParams.get("state")}"</script>` });
    }
    if (url.pathname === "/") return route.fulfill({ contentType: "text/html", body: chatPage(lang, theme) });
    if (url.pathname === "/assets/fdai-chat-engine.js") return route.fulfill({ contentType: "application/javascript", body: ENGINE });
    if (url.pathname === "/assets/fdai-console-shared.css") return route.fulfill({ contentType: "text/css", body: read("assets/css/fdai-console-shared.css") });
    if (url.pathname === "/setup/logs") return route.fulfill({ contentType: "text/html", body: SETUP });
    if (url.pathname === "/api/v1/chat/stream") {
      const insight = insights[Math.min(asked.length, insights.length - 1)];
      asked.push({ lent: request.headers()["x-fdai-azure-once"] || "", message: request.postDataJSON().message, body: request.postData() });
      const events = [["meta", { session_id: "s" }], ["delta", { text: "답변입니다." }], ["insight", insight], ["done", { answer: "답변입니다.", session_id: "s", turn_index: 0, source: "example", measurement_status: "measured" }]];
      return route.fulfill({ contentType: "text/event-stream", body: events.map(([name, data]) => `event: ${name}\ndata: ${JSON.stringify(data)}\n\n`).join("") });
    }
    if (url.pathname.startsWith("/api/") && request.headers().accept !== "text/event-stream") {
      return route.fulfill({ json: { item: "access", workspaces: [], groups: [], targets: [], may_change: true, cli_sign_in: !app, sign_in: app ? { tenant_id: "t", client_id: "c" } : null } });
    }
    return route.fulfill({ status: 404, body: "" });
  });
  const page = await context.newPage();
  await page.goto(HOME);
  await page.evaluate((question) => { window.ask(question); }, QUESTION);
  await page.waitForSelector("[data-missing-rights], [data-outside-consent]");
  const card = page.locator("[data-missing-rights], [data-outside-consent]").last();
  const shot = async (name) => { if (PICTURES) await page.screenshot({ path: path.join(PICTURES, `${name}.png`), fullPage: true }); };
  return { context, page, card, asked, errors, shot };
}

const SCENARIOS = {
  async "one click reads once with the own rights, and the sign-in is kept nowhere"(browser) {
    const on = await open(browser, { insights: [{ access_needs: [need()] }, { access_needs: [], read_as_person: 1 }] });
    await on.shot("card-ko");
    const popup = on.context.waitForEvent("page");
    await on.card.getByRole("button", { name: "이번 한 번만 내 권한으로 읽기" }).click();
    await popup;
    await on.page.waitForSelector('[data-missing-rights="used"]');
    await on.shot("read-once-ko");
    assert.deepEqual(on.asked.map((a) => [a.lent, a.message]), [["", QUESTION], ["LENT-TOKEN", QUESTION]]);
    assert.doesNotMatch(on.asked[1].body, /LENT/, "only the header carries it");
    for (const page of on.context.pages()) {
      const kept = await page.evaluate(() => JSON.stringify([{ ...localStorage }, { ...sessionStorage }, document.documentElement.outerHTML])).catch(() => "");
      assert.doesNotMatch(kept, /LENT-TOKEN|CODE/);
    }
    await on.page.evaluate((question) => window.ask(question), QUESTION);
    assert.equal(on.asked[2].lent, "", "the next question asks again");
    assert.deepEqual(on.errors, []);
  },
  async "a refused sign-in and a Console without a sign-in app say so, and nothing is asked again"(browser) {
    for (const more of [{ login: "refused" }, { app: false }]) {
      const on = await open(browser, { insights: [{ access_needs: [need()] }], ...more });
      await on.card.getByRole("button", { name: "이번 한 번만 내 권한으로 읽기" }).click();
      await on.card.locator('[role="status"][data-tone="error"]').waitFor();
      assert.match(await on.card.locator('[role="status"]').textContent(), more.login ? /동의|관리자|로그인/ : /로그인 앱이 없어/);
      assert.equal(on.asked.length, 1);
      assert.deepEqual(on.errors, []);
    }
  },
  async "the role opens the existing panel, and after it was given the question can be asked again"(browser) {
    const on = await open(browser, { lang: "en", insights: [{ access_needs: [need(), need({ key: "", command: "az role assignment create --role other" })] }] });
    await on.shot("card-en");
    assert.doesNotMatch(await on.card.textContent(), /[가-힣]/);
    await on.card.getByRole("button", { name: "Give the role" }).click();
    assert.deepEqual(await on.page.evaluate(() => window.opened), ["k1"]);
    await on.card.getByRole("button", { name: "Copy the command" }).click();
    await on.card.getByText("The command is copied", { exact: false }).waitFor();
    assert.match(await on.page.evaluate(() => window.copied), /--role other$/);
    const other = await on.context.newPage();
    await other.goto(HOME);
    await other.evaluate(() => new BroadcastChannel("fdai-log-setup").postMessage({ item: "access", phase: "applied" }));
    await on.card.getByRole("button", { name: "Ask again" }).click();
    await on.page.waitForFunction(() => document.querySelectorAll("[data-missing-rights]").length === 2);
    assert.deepEqual(on.asked.map((a) => a.lent), ["", ""]);
    assert.deepEqual(on.errors, []);
  },
  async "a role that could also change resources is only lent, never given"(browser) {
    const verdict = need({ key: null, command: undefined, role: "Network Contributor", only_lent: true, effect: { ko: "Azure가 직접 확인한 네트워크 상태와 이유를 읽습니다", en: "Reads the network state that Azure itself checked, with the reason" } });
    for (const [lang, width] of [["ko", 390], ["en", 1000]]) {
      const on = await open(browser, { lang, width, insights: [{ access_needs: [verdict] }] });
      await on.shot(`only-lent-${lang}`);
      assert.deepEqual(await on.card.getByRole("button").allTextContents(), [lang === "ko" ? "이번 한 번만 내 권한으로 읽기" : "Read once with my rights"]);
      assert.match(await on.card.textContent(), lang === "ko" ? /FDAI에 주지 않습니다/ : /FDAI does not get it/);
      if (lang === "en") assert.doesNotMatch(await on.card.textContent(), /[가-힣]/);
      assert.ok(await on.page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), "nothing is cut off");
      assert.deepEqual(on.errors, []);
    }
  },
  async "the right for a change is offered for one target and does not replace the approval"(browser) {
    const change = need({ lendable: false, for_change: true, role: "Virtual Machine Contributor", account: "id-fdai-executor", place: { ko: "vm-1", en: "vm-1" }, effect: { ko: "승인해도 FDAI가 이 리소스를 변경하지 못합니다.", en: "FDAI cannot change this resource, even after an approval." } });
    for (const [lang, width] of [["ko", 390], ["en", 1000]]) {
      const on = await open(browser, { lang, width, insights: [{ access_needs: [change] }] });
      await on.shot(`change-${lang}`);
      assert.match(await on.card.textContent(), lang === "ko" ? /변경을 실행할 권한이 없습니다[\s\S]*승인을 거쳐야/ : /still needs its approval/);
      if (lang === "en") assert.doesNotMatch(await on.card.textContent(), /[가-힣]/);
      await on.card.getByRole("button").click();
      assert.deepEqual(await on.page.evaluate(() => window.opened), ["k1"]);
      assert.ok(await on.page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), "nothing is cut off");
      assert.deepEqual(on.errors, []);
    }
  },
  async "a missing read permission of Entra shows its command for an Entra administrator"(browser) {
    const entra = need({ key: null, entra: true, lendable: false, role: "User.ReadBasic.All, Application.Read.All", command: "az rest --method POST example", account: { ko: "콘솔이 쓰는 관리 ID", en: "The managed identity of the Console" },
      place: { ko: "Entra ID (읽기만)", en: "Entra ID (read only)" }, effect: { ko: "계정 ID를 사람, 그룹, 앱 이름으로 보여 줍니다", en: "Shows the names of people, groups and apps instead of their IDs" } });
    for (const [lang, width] of [["ko", 390], ["en", 1000]]) {
      const on = await open(browser, { lang, width, insights: [{ access_needs: [entra] }] });
      await on.shot(`entra-${lang}`);
      assert.match(await on.card.textContent(), lang === "ko" ? /Entra 관리자에게 보내세요[\s\S]*콘솔이 쓰는 관리 ID/ : /The managed identity of the Console/);
      if (lang === "en") assert.doesNotMatch(await on.card.textContent(), /[가-힣]/);
      await on.card.getByRole("button").click();
      await on.card.getByText(lang === "ko" ? "전역 관리자나" : "Global Administrator", { exact: false }).waitFor();
      assert.equal(await on.page.evaluate(() => window.copied), entra.command);
      assert.ok(await on.page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), "nothing is cut off");
      assert.deepEqual(on.errors, []);
    }
  },
  async "commands inside a machine are shown first and run once, with the own rights or with a yes on a computer"(browser) {
    const target = "/subscriptions/s/resourceGroups/rg-shop/providers/Microsoft.Compute/virtualMachines/vm-1";
    const one = (is_person) => need({ key: null, role: "Virtual Machine Contributor", only_lent: true, is_person, lendable: !is_person, inside: { target, service: "nginx", commands: "df -PT\nsystemctl --failed" },
      effect: { ko: "VM 안에서 디스크, 메모리, 서비스, 최근 오류를 읽는 명령을 한 번 실행합니다", en: "Runs read-only commands once inside the VM: disks, memory, services and the last errors" }, place: { ko: "VM vm-1", en: "VM vm-1" } });
    for (const [lang, width, theme, local] of [["ko", 390, "dark", true], ["en", 1000, "light", false]]) {
      const on = await open(browser, { lang, width, theme, insights: [{ access_needs: [one(local)] }, { access_needs: [], read_as_person: local ? 0 : 1 }] });
      await on.card.locator("summary").click();
      await on.card.getByText("systemctl --failed").waitFor();
      await on.shot(`inside-${lang}`);
      if (lang === "en") assert.doesNotMatch(await on.card.textContent(), /[가-힣]/);
      assert.equal(await on.card.getByRole("button").count(), 1, "nothing here gives the role for good");
      const popup = local ? null : on.context.waitForEvent("page");
      await on.card.getByRole("button").click();
      await popup;
      for (let i = 0; i < 50 && on.asked.length < 2; i += 1) await on.page.waitForTimeout(100);
      assert.equal(on.asked[1].lent, local ? "" : "LENT-TOKEN");
      assert.deepEqual(JSON.parse(on.asked[1].body).agreed_inside, [{ target, service: "nginx" }]);
      await on.page.evaluate((question) => window.ask(question), QUESTION);
      assert.equal(JSON.parse(on.asked[2].body).agreed_inside, undefined, "a yes counts once");
      assert.ok(await on.page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), "nothing is cut off");
      assert.deepEqual(on.errors, []);
    }
  },
  async "a look into a pod and a real connection test say what they do, and exactly what was shown runs"(browser) {
    const cluster = "/subscriptions/s/resourceGroups/rg-shop/providers/Microsoft.ContainerService/managedClusters/aks-1";
    const vm = "/subscriptions/s/resourceGroups/rg-shop/providers/Microsoft.Compute/virtualMachines/vm-1";
    const pod = { target: cluster, look: "cpu", service: "java", pod: "orders-7d9c", namespace: "shop", container: "" };
    const test = { target: vm, look: "reach", service: "", to: "db-1", host: "db-1.example.com", port: 5432 };
    const ask = (inside, ko, en) => need({ key: null, role: "r", only_lent: true, is_person: true, lendable: false, inside: { ...inside, windows: false, commands: "true" }, effect: { ko, en }, place: { ko: "대상 x-1", en: "target x-1" } });
    for (const [lang, width, theme, own, one, words] of [
      ["ko", 390, "dark", pod, ask(pod, "60초 동안 CPU를 쓰는 메서드와 스레드를 읽습니다", "e"), /파드 안쪽을 확인할까요[\s\S]*2분쯤[\s\S]*파드 orders-7d9c · java/],
      ["en", 1000, "light", pod, ask(pod, "k", "Reads for 60 seconds which methods use the processor"), /Look inside the pod[\s\S]*two minutes/],
      ["ko", 1000, "light", test, ask(test, "대상에 실제로 세 번 연결해 봅니다", "e"), /실제로 연결해 볼까요[\s\S]*1분쯤[\s\S]*db-1\.example\.com:5432/],
      ["en", 390, "dark", test, ask(test, "k", "Really connects to the target three times"), /Test the connection for real/],
    ]) {
      const on = await open(browser, { lang, width, theme, insights: [{ access_needs: [one] }, { access_needs: [] }] });
      await on.shot(`look-${own.look}-${lang}`);
      assert.match(await on.card.textContent(), words);
      if (lang === "en") assert.doesNotMatch(await on.card.textContent(), /[가-힣]/);
      await on.card.getByRole("button").click();
      for (let i = 0; i < 50 && on.asked.length < 2; i += 1) await on.page.waitForTimeout(100);
      assert.deepEqual(JSON.parse(on.asked[1].body).agreed_inside, [own]);
      assert.ok(await on.page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), "nothing is cut off");
      assert.deepEqual(on.errors, []);
    }
  },
  async "an outside tool that needs a yes shows what it would send and sends exactly that once"(browser) {
    const ask = { tool: "1:search_issues", arguments: { query: "timeout" }, title: "", server: "Code", sent: "query: timeout" };
    for (const [lang, width, theme] of [["ko", 390, "dark"], ["en", 1000, "light"]]) {
      const on = await open(browser, { lang, width, theme, insights: [{ access_needs: [], outside_asks: [ask] }, { access_needs: [], outside_asks: [] }] });
      await on.shot(`outside-${lang}`);
      assert.match(await on.card.textContent(), lang === "ko" ? /외부 도구에 물어볼까요[\s\S]*search_issuesCode · query: timeout/ : /Ask an outside tool/);
      if (lang === "en") assert.doesNotMatch(await on.card.textContent(), /[가-힣]/);
      await on.card.getByRole("button").click();
      await on.page.waitForTimeout(500);
      assert.equal(on.asked.length, 2);
      assert.equal(JSON.parse(on.asked[0].body).agreed_calls, undefined);
      assert.deepEqual(JSON.parse(on.asked[1].body).agreed_calls, [{ tool: ask.tool, arguments: ask.arguments, title: "" }]);
      await on.page.evaluate((question) => window.ask(question), QUESTION);
      assert.equal(JSON.parse(on.asked[2].body).agreed_calls, undefined, "a yes counts once");
      assert.ok(await on.page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), "nothing is cut off");
      assert.deepEqual(on.errors, []);
    }
  },
  async "who lacks the right as well is not offered it, on a phone and in the dark"(browser) {
    const on = await open(browser, { theme: "dark", width: 390, insights: [{ access_needs: [need({ settling: true, key: "" }), need({ lendable: false })], person_lacks: true }] });
    await on.shot("phone-dark-ko");
    assert.equal(await on.card.getByRole("button", { name: /이번 한 번만/ }).count(), 0);
    assert.match(await on.card.textContent(), /본인 계정에도 이 권한이 없습니다/);
    assert.ok(await on.card.getByRole("button", { name: "다시 물어보기" }).isVisible());
    assert.ok(await on.page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), "nothing is cut off");
    assert.deepEqual(on.errors, []);
  },
};

(async () => {
  const browser = await loadPlaywright().chromium.launch();
  const failures = (await Promise.all(Object.entries(SCENARIOS).map(async ([name, run]) => {
    try { await run(browser); console.log(`ok   ${name}`); return 0; } catch (error) { console.error(`FAIL ${name}\n${error.stack}`); return 1; }
  }))).reduce((sum, n) => sum + n, 0);
  await browser.close();
  process.exit(failures ? 1 : 0);
})();
