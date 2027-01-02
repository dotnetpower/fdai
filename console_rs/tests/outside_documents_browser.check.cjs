// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check of documents from other places on the knowledge screen: connect a web page, Notion and
// SharePoint, see what stands in the way, read one again and disconnect it. All data here is invented.
//
// Run: node console_rs/tests/outside_documents_browser.check.cjs [folder for pictures]. Exit codes: 0 = passed, 1 = failed.
const assert = require("node:assert/strict");
const path = require("node:path");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");

const PICTURES = process.argv[2];
const VIEWS = [["ko", "light", 1440, 900], ["en", "dark", 390, 844]];
const IDENTITY = "00000000-0000-0000-0000-000000000005";
const READ_AT = 1798500000000;
const source = (id, kind, name, more) => ({ id, kind, name, address: "https://wiki.example.com/run", folder: "", below: false, connected_by: "kim", documents: [], left_out: 0, more: false, read_at_ms: READ_AT, tried_at_ms: READ_AT, failure: null, ...more });
const documentRow = (id, title) => ({ id, doc_id: id, origin: "user", editable: false, title, raw_title: title, collection: "sre-runbooks", active: true, current_version: 1, versions: [], blocks: [], markdown: "Restart the gateway.", original_filename: "https://wiki.example.com/run/disk", updated_at: "2026-12-28T00:00:00Z", updated_by: "kim" });

async function check(browser, origin, [lang, theme, width, height]) {
  const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 2 });
  page.setDefaultTimeout(10000);
  const errors = [], sent = [];
  let sources = [source("src-full", "confluence", "Operations", { address: "https://example.atlassian.net/wiki/spaces/OPS", failure: "source_sign_in_refused", documents: [{ doc_id: "src-full-1", title: "Disk full", link: "https://example.atlassian.net/wiki/spaces/OPS/pages/1" }], left_out: 2, more: true })];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.addInitScript(([l, t]) => {
    localStorage.setItem("fdai-console-browser-prefs", JSON.stringify({ lang: l }));
    localStorage.setItem("fdai-mockup-theme", t);
  }, [lang, theme]);
  await page.route(/\/api\/v1\/governance\//, async (route) => {
    const request = route.request(), at = new URL(request.url()).pathname.replace("/api/v1/governance/", "");
    const json = (body, status = 200) => route.fulfill({ status, json: body });
    const documents = sources.flatMap((s) => s.documents.map((d) => documentRow(d.doc_id, d.title)));
    if (request.method() === "GET") return json({ measurement_state: "measured", source: "test", data: { measurement_status: "measured", documents, repositories: { connections: [], tokens: {} }, document_sources: { sources, saved: { notion: false, confluence: "https://example.atlassian.net" } } } });
    const body = request.postDataJSON();
    sent.push([request.method(), at, body]);
    if (request.method() === "DELETE") { sources = sources.filter((s) => !at.endsWith(s.id)); return json({ saved: true, data: {} }); }
    if (at.endsWith("/read")) { const one = sources.find((s) => at.includes(s.id)); one.failure = null; return json({ saved: true, data: one }); }
    if (body.kind === "sharepoint") return json({ saved: false, error: "source_no_access", identity: IDENTITY }, 422);
    if (body.kind === "notion" && !body.sign_in) return json({ saved: false, error: "source_sign_in_missing" }, 422);
    const made = source(`src-${body.kind}`, body.kind, body.kind === "web" ? "Runbooks" : "Notion", { below: body.below, documents: [{ doc_id: `src-${body.kind}-1`, title: "Gateway", link: "https://wiki.example.com/run/disk" }] });
    sources.push(made);
    return json({ saved: true, data: made });
  });
  const ko = lang === "ko", say = (a, b) => (ko ? a : b);
  const list = page.locator("#knowSources"), drawer = page.locator("#fdaiPartsDrawer");
  const picture = async (name) => { if (PICTURES) { await page.waitForTimeout(400); await page.screenshot({ path: path.join(PICTURES, `outside-${name}-${lang}.png`) }); } };
  const clean = async () => { const text = await drawer.innerText(); assert.ok(ko || !/[가-힣]/.test(text), text); return text; };
  const connect = () => drawer.getByRole("button", { name: say("읽어 보고 연결", "Read and connect") }).click();

  // Closing steps back in the history a moment later.
  const leave = async () => { await page.keyboard.press("Escape"); await page.waitForURL((url) => !url.searchParams.has("item")); await page.waitForTimeout(400); };

  await page.goto(`${origin}/governance/knowledge`, { waitUntil: "commit" });
  await list.getByText("Operations").waitFor();
  await page.locator("#knowConnect").scrollIntoViewIfNeeded();
  await picture("list");
  assert.match(await page.locator("#knowFigures").innerText(), ko ? /2\s*\/ 8종류/ : /2\s*of 8/);

  // A web page, with the pages below it.
  await page.click("#knowConnect");
  for (const kind of ["sharepoint", "confluence", "notion", "web"]) {
    await drawer.locator("[name=kind]").selectOption(kind);
    await drawer.getByText(say("이 콘솔을 쓰는 모든 사람이 이 문서를 볼 수 있습니다.", "Everybody who uses this Console can see these documents.")).waitFor();
  }
  await connect();
  await drawer.getByText(say("주소를 넣으세요.", "Enter the address."), { exact: true }).waitFor();
  await drawer.locator("[name=address]").fill("https://wiki.example.com/run");
  await drawer.getByText(say("이 주소 아래에 있는 페이지도 읽습니다", "Also read the pages below this address")).click();
  await picture("form-web");
  await connect();
  await drawer.getByText(say("이 페이지와 그 아래 페이지", "This page and the pages below it")).waitFor();
  await clean();
  assert.deepEqual(sent.pop(), ["POST", "document-sources", { kind: "web", address: "https://wiki.example.com/run", folder: "", below: true, sign_in: "" }]);

  // Its document names the original.
  await leave();
  await page.locator("#knowWrap").getByText("Gateway").click();
  await drawer.getByText(say("연결해서 가져온 문서입니다", "A document of a connected place")).waitFor();
  assert.equal(await drawer.getByRole("link", { name: say("원본 열기", "Open the original") }).getAttribute("href"), "https://wiki.example.com/run/disk");
  await clean();
  await leave();

  // Notion says which steps come first.
  await list.getByText("Notion").click();
  assert.match(await clean(), ko ? /연결을 누르고 만든 통합을 추가/ : /add the integration/);
  await connect();
  await drawer.getByText(say("이 주소에 쓸 로그인 정보가 없습니다", "There is no sign-in for this address")).waitFor();
  await picture("form-notion");
  await drawer.locator("[name=token]").fill("invented");
  await connect();
  await drawer.getByText(say("저장된 로그인 정보", "Saved sign-in")).waitFor();
  assert.equal(sent.at(-1)[2].sign_in, "invented");
  await leave();

  // SharePoint without the right shows who gives it, and only for this site.
  await list.getByText("SharePoint").click();
  await drawer.locator("[name=address]").fill("https://example.sharepoint.com/sites/Ops/Shared%20Documents");
  await connect();
  await drawer.getByText("POWERSHELL", { exact: true }).waitFor();
  const commands = await drawer.locator(".cs-code-wrap, .cs-code-shell, pre").last().innerText();
  assert.ok(commands.includes(IDENTITY) && commands.includes("sites/example.sharepoint.com:/sites/Ops'") && commands.includes("roles = @('read')"), commands);
  await drawer.getByText("POWERSHELL", { exact: true }).scrollIntoViewIfNeeded();
  await clean();
  await picture("right");
  await leave();

  // A refused sign-in: change it for the same space, read again, disconnect.
  await list.getByText("Operations").click();
  assert.match(await clean(), ko ? /로그인 정보를 받아들이지 않습니다[\s\S]*전에 읽은 문서 1건은 그대로 씁니다[\s\S]*2건은 너무 크거나[\s\S]*40건까지/ : /sign-in was refused[\s\S]*What was read before stays in use \(1\)[\s\S]*2 more were left out[\s\S]*up to 40/);
  await picture("failed");
  await drawer.getByRole("button", { name: say("로그인 정보 바꾸기", "Change the sign-in") }).click();
  assert.ok(await drawer.locator("[name=address]").evaluate((node) => node.readOnly));
  await drawer.locator("[name=token]").fill("invented");
  await connect();
  await drawer.getByText(say("메일 주소와 토큰을 함께 넣으세요.", "Enter the mail address and the token together.")).waitFor();
  await leave();
  await list.getByText("Operations").click();
  await drawer.getByRole("button", { name: say("지금 다시 읽기", "Read again now") }).click();
  await drawer.getByText(say("할 일은 없습니다. 6시간마다", "Nothing needs to be done. It is read")).waitFor();
  await drawer.getByRole("button", { name: say("연결 해제", "Disconnect"), exact: true }).click();
  await drawer.getByRole("button", { name: say("연결 해제하고 문서 빼기", "Disconnect and remove the documents") }).click();
  await list.getByText("Operations").waitFor({ state: "detached" });
  assert.deepEqual(sent.at(-1).slice(0, 2), ["DELETE", "document-sources/src-full"]);

  const wide = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  assert.ok(wide <= 0, `the page is ${wide}px too wide`);
  assert.deepEqual(errors, []);
  await page.close();
}

(async () => {
  const { chromium } = loadPlaywright();
  const server = await startServer({ runtimeAssets: true });
  const browser = await chromium.launch();
  let failed = 0;
  for (const view of VIEWS) {
    try { await check(browser, `http://127.0.0.1:${server.address().port}`, view); console.log(`ok   ${view.join(" ")}`); } catch (error) { failed += 1; console.error(`FAIL ${view.join(" ")}\n${error.stack}`); }
  }
  await browser.close();
  server.closeAllConnections?.();
  server.close();
  process.exit(failed ? 1 : 0);
})();
