// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser check for the header account menu: shipped shell and CSS, fixture identity API.
//
// Run: node console_rs/tests/account_menu_browser.check.cjs
// Set FDAI_ACCOUNT_SHOTS=<dir> to also save screenshots. Exit codes: 0 = passed, 1 = failed.
const assert = require("node:assert/strict");
const path = require("node:path");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");

const TENANT = "00000000-0000-0000-0000-000000000001";
const ENTRA = {
  authenticated: true,
  can_access_console: true,
  enforcement_active: true,
  principal: {
    subject_id: "oid-1", username: "operator@contoso.com", display_name: "Sample Operator",
    tenant_id: TENANT, roles: ["Reader", "Approver"],
  },
  session: {
    source: "entra", interactive: true,
    switch_account_url: "/.auth/logout?post_logout_redirect_uri=/", end_session_url: "/.auth/logout",
  },
  login_url: "/.auth/login/aad?post_login_redirect_uri=/",
};
const NO_LINKS = { interactive: false, switch_account_url: null, end_session_url: null };
const LOCAL_CLI = { ...ENTRA, enforcement_active: false, session: { source: "azure-cli", ...NO_LINKS } };
const LOCAL_DEV = {
  ...ENTRA, enforcement_active: false, session: { source: "local-dev", ...NO_LINKS },
  principal: { subject_id: "local-dev-operator", username: "local-dev@localhost", display_name: null, tenant_id: null, roles: ["Owner"] },
};

const PHOTO = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==", "base64");
const PROFILE = {
  ...ENTRA,
  principal: { ...ENTRA.principal, tenant_name: "Contoso & Partners", photo_url: "/api/v1/auth/self/photo" },
};

async function open(browser, origin, { self, photo = null, lang = "ko", dark = false, width = 1440, height = 900, boot = null }) {
  const page = await browser.newPage({ viewport: { width, height } });
  page.setDefaultTimeout(7500);
  await page.addInitScript(([l, d]) => {
    localStorage.setItem("fdai-console-browser-prefs", JSON.stringify({ lang: l }));
    if (d) localStorage.setItem("fdai-mockup-theme", "dark");
  }, [lang, dark]);
  if (boot) await page.addInitScript((b) => { window.__FDAI_V1_BOOTSTRAP__ = b; }, boot);
  const state = { self, photo, photoRequests: 0 };
  await page.route("**/api/v1/auth/self/photo", (route) => {
    state.photoRequests += 1;
    return state.photo ? route.fulfill({ contentType: "image/png", body: state.photo }) : route.fulfill({ status: 204 });
  });
  await page.route("**/api/v1/auth/self", (route) => (state.self
    ? route.fulfill({ json: state.self })
    : route.fulfill({ status: 503, json: { error: "fixture_unavailable" } })));
  await page.goto(`${origin}/overview/dashboard`);
  const trigger = page.locator("#fdaiAccountTrigger");
  const panel = page.locator("#fdaiAccountPanel");
  await page.waitForFunction(() => !/확인 중|Checking/.test(document.getElementById("fdaiAccountTrigger").getAttribute("aria-label")));
  return { page, state, trigger, panel };
}

async function shot(page, name) {
  if (process.env.FDAI_ACCOUNT_SHOTS) await page.screenshot({ path: path.join(process.env.FDAI_ACCOUNT_SHOTS, `${name}.png`) });
}

async function checkSignedIn(browser, origin) {
  const { page, state, trigger, panel } = await open(browser, origin, { self: ENTRA, lang: "en" });
  assert.equal(await trigger.getAttribute("aria-label"), "Account menu: Sample Operator");
  assert.match(await trigger.innerText(), /Sample Operator\s+operator@contoso\.com\s+SO/);
  const box = await trigger.boundingBox();
  const theme = await page.locator("#fdaiThemeToggle").boundingBox();
  assert.ok(theme.x + theme.width <= box.x && box.x + box.width <= 1440, "account is the last header control");
  await trigger.focus();
  await page.keyboard.press("Enter");
  await panel.waitFor();
  const text = await panel.innerText();
  for (const part of ["Reader", "Approver", "Microsoft Entra ID", TENANT]) assert.ok(text.includes(part), part);
  const href = (name) => panel.getByRole("link", { name }).getAttribute("href");
  assert.equal(await href("Sign out"), ENTRA.session.end_session_url);
  assert.equal(await href("Sign in with another account"), ENTRA.session.switch_account_url);
  assert.equal(await href("View my access"), "/settings/iam");
  await shot(page, "entra-light-en");
  await page.keyboard.press("Escape");
  await panel.waitFor({ state: "hidden" });
  assert.equal(await trigger.evaluate((el) => document.activeElement === el), true);

  // A later failure must not leave the earlier account on screen.
  state.self = null;
  await page.waitForTimeout(4200); // shell GET dedup window
  await trigger.click();
  await panel.getByText("Account unavailable").waitFor();
  assert.ok(!(await trigger.innerText()).includes("operator@contoso.com"));
  assert.equal(await panel.getByRole("link").count(), 0);
  state.self = ENTRA;
  await panel.getByRole("button", { name: "Try again" }).click();
  await panel.getByText("operator@contoso.com").waitFor();
  await page.close();
}

async function checkLocal(browser, origin) {
  const cli = await open(browser, origin, { self: LOCAL_CLI, dark: true });
  await cli.trigger.click();
  await cli.panel.getByText("역할 검사가 꺼져 있습니다").waitFor();
  assert.equal(await cli.panel.getByRole("link", { name: "로그아웃" }).count(), 0);
  assert.equal(await cli.panel.getByRole("link", { name: "다른 계정으로 로그인" }).count(), 0);
  await shot(cli.page, "azure-cli-dark-ko");
  await cli.page.locator("#fdaiLangToggle").click();
  assert.match(await cli.trigger.getAttribute("aria-label"), /^Account menu: /);
  await cli.page.close();

  const dev = await open(browser, origin, { self: LOCAL_DEV });
  await dev.trigger.click();
  const text = await dev.panel.innerText();
  assert.ok(text.includes("로컬 개발 사용자") && !text.includes("local-dev@localhost"));
  assert.equal(await dev.panel.getByRole("link", { name: /Microsoft/ }).count(), 0);
  await dev.page.close();
}

async function checkProfile(browser, origin) {
  const { page, state, trigger, panel } = await open(browser, origin, { self: PROFILE, photo: PHOTO, lang: "en" });
  await trigger.locator("img").waitFor();
  await trigger.click();
  assert.match(await panel.innerText(), /Organization\s+Contoso & Partners\s+Tenant ID/);
  const photo = await panel.locator(".fdai-account-avatar img").boundingBox();
  assert.ok(photo.width >= 54 && photo.width === photo.height, `large photo fills its circle: ${photo.width}x${photo.height}`);
  await shot(page, "profile-light-en");
  await page.locator("#fdaiLangToggle").click();
  await panel.waitFor({ state: "attached" });
  assert.equal(await trigger.locator("img").count(), 1);
  assert.equal(state.photoRequests, 1, "a redraw does not request the photo again");

  // Another account must never keep the earlier photo.
  state.self = structuredClone(PROFILE);
  Object.assign(state.self.principal, { subject_id: "oid-2", display_name: "Other Person" });
  state.photo = null;
  await page.waitForTimeout(4200); // shell GET dedup window
  await page.evaluate(() => { const p = document.getElementById("fdaiAccountPanel"); p.hidePopover(); p.showPopover(); });
  await page.waitForFunction(() => /Other Person/.test(document.getElementById("fdaiAccountTrigger").textContent));
  assert.equal(await page.locator(".fdai-account-avatar img").count(), 0);
  await page.close();

  // No photo, or bytes that are not an image, keep the initials.
  await Promise.all([null, Buffer.from("not an image")].map(async (body) => {
    const none = await open(browser, origin, { self: PROFILE, photo: body });
    await none.page.waitForTimeout(400);
    assert.equal(none.state.photoRequests, 1);
    assert.match(await none.trigger.innerText(), /SO$/);
    assert.equal(await none.page.locator(".fdai-account-avatar img").count(), 0);
    await none.page.close();
  }));

  // Off by default: no photo address means no request.
  const off = await open(browser, origin, { self: ENTRA, photo: PHOTO });
  await off.page.waitForTimeout(400);
  assert.equal(off.state.photoRequests, 0);
  await off.page.close();
}

async function checkUntrusted(browser, origin) {
  const hostile = structuredClone(ENTRA);
  hostile.principal.display_name = '<img src=x onerror="window.__pwned=1">';
  hostile.principal.tenant_name = '<img src=x onerror="window.__pwned=1">';
  hostile.principal.photo_url = "https://evil.example/photo";
  hostile.session.end_session_url = "javascript:window.__pwned=1";
  hostile.session.switch_account_url = "//evil.example/.auth/logout";
  const { page, trigger, panel } = await open(browser, origin, { self: hostile, lang: "en" });
  await trigger.click();
  await panel.waitFor();
  assert.equal(await panel.locator("img").count(), 0);
  assert.equal(await panel.getByRole("link", { name: /Sign/ }).count(), 0);
  assert.equal(await page.evaluate(() => window.__pwned), undefined);
  await page.close();
}

async function checkBounds(browser, origin) {
  const longName = structuredClone(ENTRA);
  longName.principal.username = `${"long-account-name-".repeat(4)}@contoso.com`;
  const sizes = [[1440, 900], [993, 641], [768, 900], [390, 844], [360, 740]];
  await Promise.all(sizes.map(async ([width, height]) => {
    const { page, trigger, panel } = await open(browser, origin, { self: longName, width, height });
    const controls = await page.locator("#fdaiTopbar button:visible").evaluateAll((els) =>
      els.map((el) => ({ id: el.id || el.textContent.trim(), left: el.getBoundingClientRect().left, right: el.getBoundingClientRect().right })));
    for (const c of controls) assert.ok(c.left >= 0 && c.right <= width, `${c.id} is clipped at ${width}: ${c.left}..${c.right}`);
    await trigger.click();
    await panel.waitFor();
    const b = await panel.boundingBox();
    assert.ok(b.x >= 0 && b.x + b.width <= width + 1 && b.y + b.height <= height + 1, `panel fits ${width}x${height}`);
    assert.ok(await panel.evaluate((el) => el.scrollWidth <= el.clientWidth), `no sideways scroll at ${width}`);
    if (width <= 720) assert.ok((await panel.getByRole("link").first().boundingBox()).height >= 44);
    await shot(page, `bounds-${width}`);
    console.log(`Account menu ${width}x${height}: ${Math.round(b.width)}x${Math.round(b.height)}`);
    await page.close();
  }));
}

/** The header states the installed version and never a made-up one, and it keeps clear of the buttons. */
async function checkVersion(browser, origin) {
  const said = [
    [{ productVersion: "0.7.14" }, "0.7.14", "0.7.14"],
    [{ productVersion: "10.12.134-rc.1", developmentRun: true }, "10.12.134-rc.1", "10.12.134-rc.1"],
    [{ productVersion: "", developmentRun: true }, "개발 실행", "Development run"],
    [{ productVersion: "", developmentRun: false }, "버전 기록 없음", "Version not recorded"],
  ];
  for (const [boot, ko, en] of said) {
    for (const lang of ["ko", "en"]) {
      const { page } = await open(browser, origin, { self: ENTRA, lang, boot });
      for (const width of [1440, 1100, 993, 901, 900, 768, 721, 600, 481, 390]) {
        await page.setViewportSize({ width, height: 900 });
        const version = page.locator("#fdaiTopbar .brand-version");
        assert.equal((await version.textContent()).trim(), lang === "en" ? en : ko);
        assert.equal(await version.isVisible(), width > 480, `version at ${width}`);
        const gap = await page.evaluate(() => document.querySelector(".topbar-right").getBoundingClientRect().left - document.querySelector(".brand-link").getBoundingClientRect().right);
        const cut = await page.locator("#fdaiTopbar button:visible").evaluateAll((all) => all.filter((b) => b.getBoundingClientRect().right > innerWidth).length);
        assert.ok(gap >= 0 && !cut, `${lang} ${ko} at ${width}: ${Math.round(gap)}px to the buttons, ${cut} cut off`);
        if (boot === said[0][0] || boot === said[3][0]) await shot(page, `version-${lang}-${ko.length}-${width}`);
      }
      await page.close();
    }
  }
}

async function main() {
  const playwright = loadPlaywright();
  if (!playwright) throw new Error("Playwright is required for the account menu browser check.");
  const executablePath = process.env.FDAI_TEST_CHROMIUM;
  const browser = await playwright.chromium.launch(executablePath ? { executablePath } : {});
  const server = await startServer({ runtimeAssets: true });
  const origin = `http://127.0.0.1:${server.address().port}`;
  try {
    // Every scenario owns its pages, so they run side by side.
    await Promise.all([checkSignedIn, checkLocal, checkProfile, checkUntrusted, checkBounds, checkVersion].map((check) => check(browser, origin)));
    console.log("Account menu browser check passed.");
  } finally {
    await browser.close();
    await new Promise((resolve) => server.close(resolve));
  }
}

main().catch((error) => { console.error(error); process.exitCode = 1; });
