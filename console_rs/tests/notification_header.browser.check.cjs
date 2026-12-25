const assert = require("node:assert/strict");
const { loadPlaywright, startServer } = require("./detail_panel_browser.check.cjs");

const INCLUDED_SUBSCRIPTION = "00000000-0000-0000-0000-000000000001";
const OTHER_SUBSCRIPTION = "00000000-0000-0000-0000-000000000002";

// A native dialog fires "close" in a later task than the one that hides it, so focus returns a
// moment after the dialog is gone. This fails when focus does not return within the timeout.
async function waitForFocus(page, selector) {
  await page.waitForFunction((sel) => document.activeElement === document.querySelector(sel), selector, { timeout: 5000 });
}

async function checkDesktop(page, origin) {
  let guestHealthy = false;
  let fetchFails = false;
  let revision = 0;
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"], { origin });
  await page.addInitScript(() => {
    localStorage.setItem("fdai-console-browser-prefs", JSON.stringify({ lang: "en" }));
    const fetch = window.fetch.bind(window);
    window.__guestLogFetchModes = [];
    window.fetch = (input, options) => {
      if (typeof input === "string" && /^\/api\/v[14]\/operations\/live$/.test(input)) {
        window.__guestLogFetchModes.push(options?.cache);
      }
      return fetch(input, options);
    };
  });
  await page.route(/\/api\/v[14]\/operations\/(?:live|summary)(?:\?.*)?$/, async (route) => {
    if (fetchFails) return route.fulfill({ status: 503, json: { error: "fixture_unavailable" } });
    const updatedAt = new Date(Date.UTC(2026, 11, 20, 1, 0, revision++)).toISOString();
    const source = {
      source_id: "guest-logs", owner_agent: "Heimdall", updated_at: updatedAt,
      observed_at: guestHealthy ? updatedAt : "", raw_status: guestHealthy ? "healthy" : "unmeasured",
      status: guestHealthy ? "healthy" : "unmeasured", coverage: guestHealthy ? "ready" : "unmeasured",
      age_seconds: 45, stale_threshold_seconds: 3600,
      freshness_state: guestHealthy ? "fresh" : "unavailable",
      reason_codes: guestHealthy ? [] : ["collector_degraded"],
    };
    await route.fulfill({ json: { measurement_status: "measured", data: {
      source_health: [source],
      effective_scope: { monitoring: { entries: [
        { level: "subscription", state: "included", subscription: INCLUDED_SUBSCRIPTION },
        { level: "subscription", state: "excluded", subscription: OTHER_SUBSCRIPTION },
        { level: "resource_group", state: "included", subscription: OTHER_SUBSCRIPTION },
        { level: "subscription", state: "included", subscription: "https://example.com" },
      ] } },
    } } });
  });
  await page.goto(`${origin}/operations/live`);
  const trigger = page.locator("#fdaiNotifTrigger");
  const preview = page.locator("#fdaiNotifPreview");
  const badge = page.locator("#fdaiNotifCount");
  const review = preview.locator(".fdai-notif-review");
  const details = page.getByRole("dialog", { name: "Review guest log collection" });
  await badge.waitFor({ state: "visible" });
  assert.equal(await badge.textContent(), "1");
  assert.equal(await trigger.evaluate((el) => el.previousElementSibling.id), "fdaiChatTrigger");
  assert.equal(await preview.isVisible(), false);
  assert.equal(await page.locator("#fdaiChatTrigger").getAttribute("aria-expanded"), "false");

  await page.evaluate(() => window.dispatchEvent(new Event("online")));
  await trigger.focus();
  await trigger.press("Enter");
  await preview.waitFor();
  assert.equal(await review.count(), 1);
  assert.match(await review.textContent(), /Guest log collection needs review/);
  assert.equal(await review.getByRole("link").count(), 0);
  assert.equal(await review.getByText("Unread", { exact: true }).count(), 1);
  assert.equal(await badge.textContent(), "1");
  await page.keyboard.press("Escape");
  await preview.waitFor({ state: "hidden" });
  assert.equal(await trigger.evaluate((el) => document.activeElement === el), true);

  await trigger.click();
  await review.press("Enter");
  await details.waitFor();
  assert.equal(new URL(page.url()).pathname, "/operations/live");
  await badge.waitFor({ state: "hidden" });
  const portal = details.getByRole("link", { name: "Open subscription in Azure Portal" });
  assert.equal(await portal.getAttribute("href"), `https://portal.azure.com/#resource/subscriptions/${INCLUDED_SUBSCRIPTION}/overview`);
  assert.equal(await details.locator("select option").count(), 2);
  assert.match(await details.getByText("Azure Monitor Agent", { exact: true }).first().locator("..").textContent(), /Not verified/);
  await details.getByRole("button", { name: "Copy checklist" }).click();
  await details.getByRole("status").getByText("Checklist copied.").waitFor();
  const copied = await page.evaluate(() => navigator.clipboard.readText());
  assert.match(copied, /Syslog or Windows Event/);
  assert.ok(copied.includes(INCLUDED_SUBSCRIPTION) && !copied.includes(OTHER_SUBSCRIPTION));
  const refresh = async (control) => {
    const seen = page.waitForResponse((response) =>
      /^\/api\/v[14]\/operations\/live$/.test(new URL(response.url()).pathname));
    await control.click();
    return seen;
  };
  await refresh(details.getByRole("button", { name: "Check collector status again" }));
  await details.getByRole("status").getByText(/Collector status refreshed/).waitFor();
  assert.equal(await page.evaluate(() => window.__guestLogFetchModes.at(-1)), "reload");
  await page.keyboard.press("Escape");
  await details.waitFor({ state: "hidden" });
  await waitForFocus(page, "#fdaiNotifTrigger");
  await trigger.click();
  assert.equal(await review.count(), 1);
  assert.equal(await review.getByText("Read", { exact: true }).count(), 1);
  assert.equal(await badge.isVisible(), false);
  const sampleMode = page.locator('#fdaiTopbar [data-data-mode="sample"]');
  await sampleMode.click();
  await preview.waitFor({ state: "hidden" });
  await trigger.click();
  await preview.getByText("Review requests are available in Live mode.").waitFor();
  assert.equal(await review.count(), 0);
  await preview.getByRole("button", { name: "All notifications" }).click();
  assert.equal(await page.locator("#fdaiNotifList").getByText("Guest log collection needs review").count(), 0);
  await page.keyboard.press("Escape");
  await page.locator('#fdaiTopbar [data-data-mode="live"]').click();

  await trigger.click();
  await preview.getByRole("button", { name: "All notifications" }).click();
  await page.getByRole("heading", { name: "Notification Center" }).waitFor();
  assert.equal(await preview.isVisible(), false);
  const centerReview = page.locator("#fdaiNotifList").getByRole("button", { name: /Guest log collection needs review/ });
  await centerReview.click();
  await details.waitFor();
  assert.equal(await page.locator("#fdaiNotifBackdrop").isVisible(), false);
  fetchFails = true;
  await refresh(details.getByRole("button", { name: "Check collector status again" }));
  await details.getByRole("status").getByText(/Could not verify/).waitFor();
  assert.equal(await portal.count(), 0);
  fetchFails = false;
  guestHealthy = true;
  await refresh(details.getByRole("button", { name: "Check collector status again" }));
  await details.getByText("Reported healthy", { exact: true }).waitFor();
  assert.match(await details.getByText("Observation time reported by the collector").locator("..").textContent(), /2026/);
  await details.getByRole("button", { name: "Close", exact: true }).click();
  await details.waitFor({ state: "hidden" });
  await waitForFocus(page, "#fdaiNotifTrigger");

  await trigger.click();
  await preview.getByText("No requests to review.").waitFor();
  assert.equal(await badge.isVisible(), false);
  await page.keyboard.press("Escape");
  for (const [width, height] of [[1440, 900], [993, 641], [390, 844]]) {
    guestHealthy = false;
    await page.setViewportSize({ width, height });
    await refresh(page.locator("#liveRefreshNowBtn"));
    await trigger.click();
    await review.click();
    await details.waitFor();
    const box = await details.boundingBox();
    assert.ok(box.x >= 0 && box.x + box.width <= width + 1 && box.y + box.height <= height + 1);
    assert.ok(await details.evaluate((el) => el.scrollWidth <= el.clientWidth));
    if (width <= 720) assert.ok((await details.getByRole("button", { name: "Copy checklist" }).boundingBox()).height >= 44);
    console.log(`Guest log detail ${width}x${height}: ${Math.round(box.width)}x${Math.round(box.height)}`);
    await page.keyboard.press("Escape");
    await details.waitFor({ state: "hidden" });
  }
}

async function checkBounds(page, origin, width, height) {
  await page.setViewportSize({ width, height });
  await page.goto(`${origin}/overview/dashboard`);
  await page.locator("#fdaiNotifTrigger").click();
  const panel = page.locator("#fdaiNotifPreview");
  await panel.waitFor();
  const bounds = await panel.boundingBox();
  const trigger = await page.locator("#fdaiNotifTrigger").boundingBox();
  const theme = await page.locator("#fdaiThemeToggle").boundingBox();
  const chat = await page.locator("#fdaiChatTrigger").boundingBox();
  assert.ok(bounds.x >= 0 && bounds.x + bounds.width <= width + 1 && bounds.y + bounds.height <= height);
  assert.ok(chat.x + chat.width <= trigger.x && trigger.x + trigger.width <= theme.x);
  assert.ok(trigger.x + trigger.width <= width && theme.x + theme.width <= width);
  assert.ok(await panel.evaluate((el) => el.scrollWidth <= el.clientWidth));
  if (width <= 720) assert.ok(trigger.width >= 44 && trigger.height >= 44);
  console.log(`Header ${width}x${height}: popover ${Math.round(bounds.width)}x${Math.round(bounds.height)}, hit target ${trigger.width}x${trigger.height}`);
}

async function main() {
  const playwright = loadPlaywright();
  if (!playwright) throw new Error("Playwright is required for the notification browser check.");
  const executablePath = process.env.FDAI_TEST_CHROMIUM;
  const browser = await playwright.chromium.launch(executablePath ? { executablePath } : {});
  const server = await startServer({ runtimeAssets: true });
  const origin = `http://127.0.0.1:${server.address().port}`;
  try {
    const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
    page.setDefaultTimeout(7500);
    await checkDesktop(page, origin);
    await page.unrouteAll();
    for (const [width, height] of [[1440, 900], [993, 641], [390, 844]]) {
      await checkBounds(page, origin, width, height);
    }
    console.log("Notification header browser check passed.");
  } finally {
    await browser.close();
    await new Promise((resolve) => server.close(resolve));
  }
}

main().catch((error) => { console.error(error); process.exitCode = 1; });
