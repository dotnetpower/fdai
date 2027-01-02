// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check of the rights of a connected repository: switch on posting of issues or work items, see
// why it is refused without a token, and switch it off again. All data here is invented.
//
// Run: node console_rs/tests/repository_rights_browser.check.cjs [folder for pictures]. Exit codes: 0 = passed, 1 = failed.
const assert = require("node:assert/strict");
const path = require("node:path");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");

const PICTURES = process.argv[2];
const VIEWS = [["ko", "light", 1440, 900], ["en", "dark", 1440, 900], ["ko", "dark", 390, 844], ["en", "light", 390, 844]];
const repository = (id, service, name) => ({ id, service, repository: name, branch: "", read_branch: "main", folder: "", with_token: true, with_code: true, connected_by: "kim", commit_sha: "9f1c2ab49f1c", read_at_ms: 1798500000000, failure: null, left_out: 0, files: [] });

async function check(browser, origin, [lang, theme, width, height]) {
  const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 2 });
  page.setDefaultTimeout(10000);
  const errors = [], sent = [];
  const all = [repository("repo-1", "github", "example/shop"), repository("repo-2", "azure-devops", "example/team/web")];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.addInitScript(([l, t]) => {
    localStorage.setItem("fdai-console-browser-prefs", JSON.stringify({ lang: l }));
    localStorage.setItem("fdai-mockup-theme", t);
  }, [lang, theme]);
  await page.route(/\/api\/v1\/governance\//, async (route) => {
    const request = route.request(), at = new URL(request.url()).pathname.replace("/api/v1/governance/", "");
    const json = (body, status = 200) => route.fulfill({ status, json: body });
    if (request.method() === "GET") return json({ measurement_state: "measured", source: "test", data: { measurement_status: "measured", documents: [], repositories: { connections: all, tokens: { github: true } } } });
    const [, id, what] = at.match(/^repositories\/([^/]+)\/(code|issues)$/) || [];
    const body = request.postDataJSON(), one = all.find((r) => r.id === id);
    sent.push([id, what, body.allowed]);
    if (what === "issues" && one.service === "azure-devops") return json({ saved: false, error: "repository_token_missing" }, 422);
    one[what === "code" ? "with_code" : "with_issues"] = body.allowed;
    return json({ saved: true, data: one });
  });
  const ko = lang === "ko", say = (a, b) => (ko ? a : b);
  await page.goto(`${origin}/governance/repositories`, { waitUntil: "commit" });
  const host = page.locator('.panel-view[data-panel-id="repositories"]');
  const drawer = page.locator("#fdaiPartsDrawer");
  await host.getByText("example/shop").click();
  await drawer.getByRole("button", { name: say("이슈 올리기 켜기", "Let people post issues") }).click();
  await drawer.getByRole("button", { name: say("이슈 올리기 끄기", "Stop posting issues") }).waitFor();
  await drawer.getByRole("button", { name: say("3개 더 보기", "Show 3 more") }).click();
  const text = await drawer.innerText();
  assert.match(text, ko ? /읽기, 이슈 만들기 \(저장된 토큰\)/ : /Read, make issues \(saved token\)/);
  assert.match(text, ko ? /새 이슈만 사람이 확인하고 올립니다/ : /Only new issues are posted, each one by a person/);
  assert.ok(ko || !/[가-힣]/.test(text), text);
  // The drawer slides in, and a shadow or a handle at its edge is no content.
  await page.waitForTimeout(400);
  const wide = await drawer.evaluate((root) => {
    const right = root.getBoundingClientRect().right;
    return [...root.querySelectorAll("button, p, dd, dt, h2, h3")].filter((node) => node.getClientRects().length && node.getBoundingClientRect().right > right + 1).map((node) => node.textContent);
  });
  assert.deepEqual(wide, []);
  if (PICTURES) await page.screenshot({ path: path.join(PICTURES, `repository-${lang}-${theme}-${width}.png`) });
  await drawer.getByRole("button", { name: say("이슈 올리기 끄기", "Stop posting issues") }).click();
  await drawer.getByRole("button", { name: say("이슈 올리기 켜기", "Let people post issues") }).waitFor();
  await page.keyboard.press("Escape");
  await host.getByText("example/team/web").click();
  await drawer.getByRole("button", { name: say("작업 항목 올리기 켜기", "Let people post work items") }).click();
  await drawer.getByText(say("토큰이 저장되어 있지 않습니다", "token is saved for this service")).waitFor();
  assert.deepEqual(sent, [["repo-1", "issues", true], ["repo-1", "issues", false], ["repo-2", "issues", true]]);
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
