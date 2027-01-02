// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check of the draft of a guide about a connected repository: made in the drawer, checked and
// completed in the document editor, and saved by the person. All data here is invented.
//
// Run: node console_rs/tests/repository_guide_browser.check.cjs [folder for pictures]. Exit codes: 0 = passed, 1 = failed.
const assert = require("node:assert/strict");
const path = require("node:path");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");

const PICTURES = process.argv[2];
const VIEWS = [["ko", "light", 1440, 900], ["en", "dark", 390, 844]];
const repository = (id, name, code) => ({ id, service: "github", repository: name, branch: "", read_branch: "main", folder: "", with_token: true, with_code: code, connected_by: "kim", commit_sha: "9f1c2ab49f1c", read_at_ms: 1798500000000, failure: null, left_out: 0, files: [] });
const DRAFTS = {
  ko: ["shop 저장소 안내", "# shop 저장소 안내\n> 2027-01-02에 example/shop 저장소의 main 브랜치(커밋 9f1c2ab49f)에서 읽은 내용입니다. 저장소가 바뀌어도 이 문서는 저절로 바뀌지 않습니다.\n\n## 하는 일\nTakes the orders of the web shop and bills them. It reads the order queue, asks the payment service, and writes the result to the order database so that the web shop can show it.\n\n## 실행\n- `Dockerfile`: 기본 이미지 `node:20-alpine`, 포트 8080, 시작 명령 `[\"node\", \"server.js\"]`\n\n## 필요한 설정값\n- `ORDER_DB_URL`, `ORDER_LIMIT`, `ORDER_QUEUE`\n\n## 저장소에 없어 사람이 채울 내용\n- [ ] 장애가 났을 때 연락할 사람이나 팀:\n- [ ] 다시 시작하는 방법과 이전 버전으로 되돌리는 방법:\n\n## 출처\n- https://github.com/example/shop/tree/9f1c2ab49f\n"],
  en: ["shop repository guide", "# shop repository guide\n> Read on 2027-01-02 from branch main of example/shop (commit 9f1c2ab49f). This document does not change by itself when the repository does.\n\n## What it does\nTakes the orders of the web shop and bills them.\n\n## How it starts\n- `Dockerfile`: base image `node:20-alpine`, port 8080, start command `[\"node\", \"server.js\"]`\n\n## To be filled in by a person\n- [ ] Who to call when it fails:\n\n## Source\n- https://github.com/example/shop/tree/9f1c2ab49f\n"],
};

async function check(browser, origin, [lang, theme, width, height]) {
  const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 2 });
  page.setDefaultTimeout(10000);
  const errors = [], sent = [], saved = [];
  const all = [repository("repo-1", "example/shop", true), repository("repo-2", "example/old", false)];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.addInitScript(([l, t]) => {
    localStorage.setItem("fdai-console-browser-prefs", JSON.stringify({ lang: l }));
    localStorage.setItem("fdai-mockup-theme", t);
  }, [lang, theme]);
  await page.route(/\/api\/v1\/governance\//, async (route) => {
    const request = route.request(), at = new URL(request.url()).pathname.replace("/api/v1/governance/", "");
    const json = (body, status = 200) => route.fulfill({ status, json: body });
    if (request.method() === "GET") return json({ measurement_state: "measured", source: "test", data: { measurement_status: "measured", documents: saved, repositories: { connections: all, tokens: { github: true } } } });
    const body = request.postDataJSON();
    sent.push([at, body]);
    if (at === "repositories/repo-2/guide") return json({ saved: false, error: "repository_code_off" }, 422);
    if (at === "repositories/repo-1/guide") return json({ saved: true, data: { title: DRAFTS[body.lang][0], markdown: DRAFTS[body.lang][1], left_out: 0 } });
    if (at === "documents") {
      const document = { doc_id: "doc-1", title: body.title, collection: body.collection, markdown: body.markdown, blocks: body.blocks, version: "v1", origin: "user" };
      saved.push(document);
      return json({ persisted: true, data: { document } });
    }
    return json({}, 404);
  });
  const ko = lang === "ko", say = (a, b) => (ko ? a : b);
  await page.goto(`${origin}/governance/repositories`, { waitUntil: "commit" });
  const host = page.locator('.panel-view[data-panel-id="repositories"]'), drawer = page.locator("#fdaiPartsDrawer");
  const make = drawer.getByRole("button", { name: say("안내 문서 초안 만들기", "Draft a guide") });
  await host.getByText("example/old").click();
  await make.click();
  await drawer.getByText(say("먼저 '코드 읽기 켜기'를 누르세요", "Let the chat read the code\" first")).waitFor();
  await page.keyboard.press("Escape");
  await page.waitForURL((url) => !url.searchParams.has("item"));
  await host.getByText("example/shop").click();
  await page.waitForTimeout(400);
  if (PICTURES) await page.screenshot({ path: path.join(PICTURES, `guide-drawer-${lang}-${width}.png`) });
  await make.click();
  const editor = page.locator("#govDocEditorPane");
  await editor.waitFor();
  assert.equal(await page.locator("#govDocEditTitle").inputValue(), DRAFTS[lang][0]);
  await editor.getByText(say("아직 저장하지 않았습니다", "it is not saved yet")).waitFor();
  await page.waitForTimeout(900);
  const all_ = await editor.locator("textarea.gov-doc-block-input").evaluateAll((nodes) => nodes.map((node) => [node.value, node.scrollHeight - node.clientHeight]));
  assert.deepEqual(all_.filter(([, hidden]) => hidden > 4).map(([text]) => text), [], "every text can be read without scrolling inside its field");
  const narrow = await editor.locator("textarea.gov-doc-block-input").first().evaluate((node) => node.getBoundingClientRect().width);
  assert.ok(narrow > 180, `a text is ${narrow} px wide`);
  if (PICTURES) await page.screenshot({ path: path.join(PICTURES, `guide-editor-${lang}-${width}.png`), fullPage: true });
  // A reload keeps the draft, because nothing is saved yet.
  await page.reload({ waitUntil: "commit" });
  await editor.waitFor();
  assert.equal(await page.locator("#govDocEditTitle").inputValue(), DRAFTS[lang][0]);
  const open = editor.locator("textarea").filter({ hasText: "" });
  const at = await open.evaluateAll((nodes, text) => nodes.findIndex((node) => node.value.startsWith(text)), say("장애가 났을 때", "Who to call"));
  await open.nth(at).fill(say("장애가 났을 때 연락할 사람이나 팀: 결제 팀", "Who to call when it fails: the payment team"));
  await editor.locator("#govDocCommitBtn").click();
  await editor.waitFor({ state: "hidden" });
  const body = sent.at(-1)[1];
  assert.equal(body.collection, "arch-guides");
  assert.match(body.markdown, ko ? /팀: 결제 팀/ : /fails: the payment team/);
  assert.ok(!body.blocks.some((block) => block.type === "causal_rule"));
  assert.equal(await page.evaluate(() => sessionStorage.getItem("fdai-document-draft")), null);
  assert.equal(new URL(page.url()).searchParams.has("doc_draft"), false);
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth > document.documentElement.clientWidth), false);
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
