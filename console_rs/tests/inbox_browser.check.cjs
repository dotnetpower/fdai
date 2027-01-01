// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The bell with stored alerts: count, preview, window, reading, and a failed read.
// FDAI_TEST_SHOTS=<folder> keeps pictures. All data here is invented.

const assert = require("node:assert/strict");
const path = require("node:path");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");

const SUBSCRIPTION = "00000000-0000-0000-0000-000000000001";
const ago = (minutes) => Math.floor(Date.now() / 1000) - minutes * 60;
const mark = (key) => ({ key, from: 1, to: 2, until: 3 });

function inbox() {
  const item = (n, severity, minutes) => ({
    title: { ko: `인터넷에서 열린 리소스: vm-web-${n}`, en: `Open to the internet: vm-web-${n}` },
    body: { ko: "포트 22가 모든 주소에 열려 있습니다. | 공용 IP 주소가 연결되어 있습니다.", en: "Port 22 is open to every address. | It has a public IP address." },
    severity, scope: SUBSCRIPTION, at: ago(minutes), last: ago(1),
  });
  const lost = {
    title: { ko: "FDAI의 Azure 권한이 사라짐: Reader", en: "FDAI lost a role in Azure: Reader" },
    body: { ko: "FDAI의 Core 관리 ID가 구독 1에서 Reader 역할을 잃었습니다. 리소스를 읽지 못합니다.", en: "The Core identity of FDAI no longer has Reader on Subscription 1. FDAI cannot read the resources there." },
    next: { ko: "일부러 회수한 것이 아니면 부족한 권한 목록에서 다시 주세요.", en: "If nobody took it back on purpose, give it again in the list of missing permissions." },
    severity: "high", scope: SUBSCRIPTION, at: ago(3000), last: ago(3000), fix: "access",
  };
  return {
    measurement_status: "measured",
    unread: 4,
    until: { work: 100, message: 200, approval: 300 },
    counts: { muted: 12, lower: 40, more: false },
    rows_left: 0,
    rows: [
      { kind: "work", severity: "critical", unread: 3, count: 12, critical: 2, told_at: ago(4), mark: mark("work:1"), title: { ko: "위험 포트 인터넷 개방", en: "Risky port open to the internet" }, more_kinds: 2, by: "person", account: "kim", account_named: true, places: [{ name: "rg-shop", ref: "scope-0000000000000001/resource-group/rg-shop" }, { name: "rg-web", ref: "scope-0000000000000001/resource-group/rg-web" }], more_places: 1, href: "/operations/alert-quality?item=work:a1" },
      { kind: "message", severity: "critical", unread: 2, count: 2, critical: 1, told_at: ago(9), mark: mark("message:2"), title: item(1).title, items: [item(1, "critical", 9), item(2, "high", 30)] },
      { kind: "work", severity: "high", unread: 1, count: 1, critical: 0, told_at: ago(50), mark: mark("work:3"), title: { ko: "백업 작업 실패", en: "Backup job failure" }, more_kinds: 0, by: "system", account: "", places: [{ name: "rg-data", ref: "scope-0000000000000001/resource-group/rg-data" }], more_places: 0, href: "/operations/alert-quality?item=a3" },
      { kind: "approval", severity: "", unread: 2, count: 2, critical: 0, told_at: ago(70), mark: mark("approval:4"), title: { ko: "승인을 기다리는 요청", en: "Requests that wait for an approval" }, href: "/operations/hil-queue" },
      { kind: "work", severity: "high", unread: 0, count: 5, critical: 0, told_at: ago(3000), mark: mark("work:5"), title: { ko: "승인 기록 없는 변경", en: "Change without an approval record" }, more_kinds: 0, by: "service", account: "id-build", account_named: true, places: [], more_places: 0, href: "/operations/alert-quality?item=work:a5" },
      { kind: "message", severity: "high", unread: 0, count: 1, critical: 0, told_at: ago(3000), mark: mark("message:6"), title: lost.title, items: [lost] },
    ],
  };
}

const SIZES = [[1440, 900], [390, 844]];

async function check(browser, origin, lang, theme, [width, height]) {
  const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 2 });
  page.setDefaultTimeout(10000);
  const name = `${lang}-${theme}-${width}`;
  const shots = process.env.FDAI_TEST_SHOTS;
  const shot = (what) => (shots ? page.screenshot({ path: path.join(shots, `${name}-${what}.png`) }) : null);
  const errors = [];
  const sent = [];
  let fails = false;
  page.on("pageerror", (error) => errors.push(error.message));
  await page.addInitScript(([l, t]) => {
    localStorage.setItem("fdai-console-browser-prefs", JSON.stringify({ lang: l }));
    localStorage.setItem("fdai-mockup-theme", t);
  }, [lang, theme]);
  await page.route(/\/api\/v1\/notifications\/inbox$/, (route) => (fails ? route.fulfill({ status: 503, json: {} }) : route.fulfill({ json: inbox() })));
  await page.route(/\/api\/v1\/notifications\/inbox\/read$/, (route) => {
    sent.push(route.request().postDataJSON());
    return route.fulfill({ json: { saved: true } });
  });
  await page.route("**/azure-icons/**", (route) => route.fulfill({ path: path.join(__dirname, "../../tools/architecture-diagrams/assets/azure", path.basename(new URL(route.request().url()).pathname)), contentType: "image/svg+xml" }).catch(() => route.fulfill({ status: 404 })));
  await page.goto(`${origin}/overview/dashboard`);
  const t = (ko, en) => (lang === "ko" ? ko : en);
  const badge = page.locator("#fdaiNotifCount");
  await badge.waitFor({ state: "visible" });
  const stored = async () => page.evaluate(() => window.fdaiInbox.unreadCount());
  assert.equal(await stored(), 4);
  assert.ok(await badge.evaluate((el) => el.classList.contains("is-critical")));

  await page.locator("#fdaiNotifTrigger").click();
  const preview = page.locator("#fdaiNotifPreview");
  await preview.waitFor();
  assert.ok(await preview.locator(".fdai-inbox-row").count() >= 3);
  assert.ok(await preview.evaluate((el) => el.scrollWidth <= el.clientWidth));
  await shot("preview");

  await page.locator("#fdaiNotifOpenCenter").click();
  const list = page.locator("#fdaiNotifList");
  await list.getByText(t("서비스 계정 id-build", "Service account id-build")).waitFor();
  assert.equal(await list.locator(".fdai-inbox-row").count(), 6);
  assert.equal(await list.locator(".fdai-inbox-row.is-unread").count(), 4);
  assert.match(await list.textContent(), t(/꺼 둔 알림 12건/, /12 muted alerts/));
  assert.ok(await list.evaluate((el) => el.scrollWidth <= el.clientWidth), "no sideways scrolling");
  await shot("window");

  // A message explains itself in the panel, and only this line counts as read.
  await list.locator('[data-inbox-key="message:2"]').click();
  const drawer = page.locator("#fdaiDrawerPanel");
  await drawer.getByText("vm-web-2", { exact: false }).first().waitFor();
  assert.deepEqual(sent, [{ marks: [mark("message:2")] }]);
  assert.equal(await stored(), 3);
  await page.waitForTimeout(400);
  await shot("message");
  await page.keyboard.press("Escape");

  // A role that FDAI lost leads to the place where it is given back.
  await page.evaluate(() => window.fdaiNotifications.openModal());
  await list.locator('[data-inbox-key="message:6"]').click();
  const give = drawer.getByRole("link", { name: t("부족한 권한 열기", "Open the missing permissions") });
  assert.equal(await give.getAttribute("href"), "/settings/iam?tab=identities");
  await page.waitForTimeout(400);
  await shot("lost-role");
  await page.keyboard.press("Escape");

  // Reading everything sends the times of the list that was shown.
  await page.evaluate(() => window.fdaiNotifications.openModal());
  await page.locator("#fdaiNotifBackdrop").getByRole("button", { name: t("모두 읽음", "Mark all read") }).click();
  assert.deepEqual(sent[1], { all: { work: 100, message: 200, approval: 300 } });
  assert.equal(await stored(), 0);
  assert.equal(await list.locator(".is-unread.fdai-inbox-row").count(), 0);

  // A failed read keeps the list and says so.
  fails = true;
  await page.evaluate(() => window.fdaiInbox.refresh());
  await list.getByText(t("새 알림을 확인하지 못했습니다", "Could not check for new alerts"), { exact: false }).waitFor();
  assert.equal(await list.locator(".fdai-inbox-row").count(), 6);
  fails = false;
  await list.getByRole("button", { name: t("다시 시도", "Try again") }).click();
  await page.waitForFunction(() => window.fdaiInbox.unreadCount() === 4);

  // Work opens on the alert screen, and it was read before the page changes.
  await list.locator('[data-inbox-key="work:1"]').click();
  await page.waitForURL(/\/operations\/alert-quality\?item=work(:|%3A)a1/);
  assert.deepEqual(sent[2], { marks: [mark("work:1")] });
  assert.deepEqual(errors, [], name);
  await page.close();
  console.log(`Inbox ${name}: passed`);
}

async function main() {
  const playwright = loadPlaywright();
  if (!playwright) throw new Error("Playwright is required for the inbox browser check.");
  const executablePath = process.env.FDAI_TEST_CHROMIUM;
  const browser = await playwright.chromium.launch(executablePath ? { executablePath } : {});
  const server = await startServer({ runtimeAssets: true });
  const origin = `http://127.0.0.1:${server.address().port}`;
  try {
    for (const size of SIZES) for (const lang of ["ko", "en"]) await check(browser, origin, lang, lang === "ko" ? "light" : "dark", size);
    await check(browser, origin, "ko", "dark", SIZES[0]);
  } finally {
    await browser.close();
    await new Promise((resolve) => server.close(resolve));
  }
}

main().catch((error) => { console.error(error); process.exitCode = 1; });
