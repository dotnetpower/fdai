// Real-browser scenarios for the detail panel contract. Run through detail_panel_browser.check.cjs:
//   node tests/detail_panel_browser.check.cjs
// Exit codes: 0 all checks pass, 1 a check failed, 2 Playwright/Chromium is not available.
const path = require("node:path");
const fs = require("node:fs");

const PANEL = "#fdaiDrawerPanel";
const BACKDROP = "#fdaiDrawerBackdrop";

async function run(harness) {
  const playwright = harness.loadPlaywright();
  if (!playwright) {
    console.log(JSON.stringify({ status: "needs-infrastructure", reason: "playwright not installed" }));
    return 2;
  }
  let browser;
  try {
    browser = await playwright.chromium.launch();
  } catch (err) {
    console.log(JSON.stringify({ status: "needs-infrastructure", reason: String(err && err.message).slice(0, 200) }));
    return 2;
  }
  const server = await harness.startServer();
  const origin = `http://127.0.0.1:${server.address().port}`;
  const deepLink = `${origin}/overview/dashboard?item=${harness.INCIDENT_ID}`;
  const shotDir = process.env.FDAI_DETAIL_PANEL_SHOTS || "";
  const checks = [];
  const measures = {};
  const check = (name, ok, detail) => checks.push({ name, ok: Boolean(ok), detail });

  async function newPage(viewport, extra) {
    const context = await browser.newContext({ viewport, ...(extra || {}) });
    const page = await context.newPage();
    await page.addInitScript(() => {
      window.__pushCount = 0;
      const push = history.pushState.bind(history);
      history.pushState = (...args) => { window.__pushCount += 1; return push(...args); };
    });
    const errors = [];
    page.on("pageerror", (e) => errors.push(String(e && e.message)));
    return { context, page, errors };
  }
  const drawerOpen = (page) => page.evaluate((sel) => {
    const bd = document.querySelector(sel);
    return Boolean(bd && !bd.hidden);
  }, BACKDROP);
  const waitOpen = (page) => page.waitForFunction((sel) => {
    const bd = document.querySelector(sel);
    return bd && !bd.hidden;
  }, BACKDROP, { timeout: 8000 });
  const waitClosed = (page) => page.waitForFunction((sel) => {
    const bd = document.querySelector(sel);
    return !bd || bd.hidden;
  }, BACKDROP, { timeout: 8000 });
  const geometry = (page) => page.evaluate((sel) => {
    const panel = document.querySelector(sel);
    const body = document.getElementById("fdaiDrawerBody");
    const close = document.getElementById("fdaiDrawerClose");
    const primary = panel.querySelector(".ov-dr-action.is-primary");
    const r = panel.getBoundingClientRect();
    const c = close.getBoundingClientRect();
    const cs = getComputedStyle(panel);
    return {
      mode: panel.getAttribute("data-detail-mode"),
      ariaModal: panel.getAttribute("aria-modal"),
      role: panel.getAttribute("role"),
      rect: [Math.round(r.left), Math.round(r.top), Math.round(r.width), Math.round(r.height)],
      viewport: [innerWidth, innerHeight],
      docOverflowX: document.documentElement.scrollWidth - innerWidth,
      bodyOverflowX: body ? body.scrollWidth - body.clientWidth : null,
      close: [Math.round(c.width), Math.round(c.height)],
      closeLabel: close.getAttribute("aria-label"),
      animationName: cs.animationName,
      animationDuration: cs.animationDuration,
      primaryBottom: primary ? Math.round(primary.getBoundingClientRect().bottom) : null,
      active: document.activeElement && document.activeElement.id,
    };
  }, PANEL);
  async function shot(page, name) {
    if (!shotDir) return;
    fs.mkdirSync(shotDir, { recursive: true });
    await page.screenshot({ path: path.join(shotDir, `${name}.png`) });
  }

  try {
    // 1. Deep link, desktop: four blocks.
    {
      const { context, page, errors } = await newPage({ width: 1440, height: 900 });
      await page.goto(deepLink, { waitUntil: "load" });
      await waitOpen(page);
      await page.waitForTimeout(400);
      const blocks = await page.evaluate((sel) => {
        const panel = document.querySelector(sel);
        const visible = (el) => Boolean(el && el.getClientRects().length);
        const details = Array.from(panel.querySelectorAll("details")).filter(visible);
        // Visual order of the four blocks: head, key facts, next action, collapsed evidence.
        const marks = [["head", ".drawer-head"], ["summary", "#fdaiDrawerBody"], ["facts", ".ov-dr-stat-grid"], ["actions", ".ov-dr-actions"], ["evidence", "details.drawer-tech-details"]]
          .map(([name, q]) => [name, panel.querySelector(q)])
          .filter(([, el]) => visible(el))
          .sort((x, y) => x[1].getBoundingClientRect().top - y[1].getBoundingClientRect().top);
        const order = marks.map(([name]) => name);
        const actions = panel.querySelector(".ov-dr-actions");
        const jump = document.getElementById("fdaiDrawerJump");
        const pre = details[0] ? details[0].querySelector("pre") : null;
        return {
          order,
          title: (document.getElementById("fdaiDrawerTitle") || {}).textContent,
          detailsCount: details.length,
          detailsOpen: details.map((d) => d.open),
          jsonVisible: visible(pre),
          hasJson: Boolean(pre),
          facts: Array.from(panel.querySelectorAll(".ov-dr-stat-grid .ov-dr-stat")).filter(visible).length,
          actionLinks: actions ? Array.from(actions.querySelectorAll("a, button")).filter(visible).length : -1,
          primary: actions ? Array.from(actions.querySelectorAll(".ov-dr-action.is-primary")).filter(visible).length : -1,
          accent: Array.from(panel.querySelectorAll(".drawer-foot .fdai-btn-accent, .drawer-foot .cs-btn-primary")).filter(visible).length,
          footButtons: Array.from(panel.querySelectorAll(".drawer-foot button, .drawer-foot a")).filter(visible).map((el) => el.id),
          boundaryNotes: Array.from(panel.querySelectorAll(".ov-drawer-boundary-note")).filter(visible).length,
          jumpVisible: visible(jump),
          jumpMerged: jump ? jump.getAttribute("data-drawer-merged") : null,
          item: new URL(location.href).searchParams.get("item"),
        };
      }, PANEL);
      measures.blocks = blocks;
      const g = await geometry(page);
      measures.desktop = g;
      check("deep link opens the panel with no page error", errors.length === 0, errors.slice(0, 3));
      check("deep link keeps ?item", blocks.item === harness.INCIDENT_ID, blocks.item);
      check("four blocks in order: head, key facts, next action, collapsed evidence", blocks.order.join(">") === "head>summary>facts>actions>evidence", blocks.order);
      check("key facts are limited to 4-6", blocks.facts >= 4 && blocks.facts <= 6, blocks.facts);
      check("one primary action and at most two secondary links", blocks.primary === 1 && blocks.actionLinks >= 1 && blocks.actionLinks <= 3, blocks);
      check("footer keeps only ask-chat and close, without a second accent", blocks.accent === 0 && blocks.footButtons.join(",") === "fdaiDrawerAskChat,fdaiDrawerDismiss", blocks.footButtons);
      check("read-only boundary note is shown once", blocks.boundaryNotes === 1, blocks.boundaryNotes);
      check("one closed technical-evidence disclosure holds the JSON", blocks.detailsCount === 1 && blocks.detailsOpen[0] === false && blocks.hasJson && !blocks.jsonVisible, blocks);
      check("footer jump is merged into the action block", !blocks.jumpVisible, blocks.jumpMerged);
      check("desktop is a modal overlay dialog", g.mode === "overlay" && g.ariaModal === "true" && g.role === "dialog", g);
      check("desktop has no horizontal overflow", g.docOverflowX <= 0 && g.bodyOverflowX <= 0, g);
      check("primary action is visible without scrolling", g.primaryBottom !== null && g.primaryBottom < g.viewport[1], g.primaryBottom);
      check("unified close label", g.closeLabel === "상세 패널 닫기", g.closeLabel);
      check("initial focus is on the close button", g.active === "fdaiDrawerClose", g.active);
      check("open motion is the shared 0.16s slide", g.animationDuration === "0.16s", [g.animationName, g.animationDuration]);
      await shot(page, "dashboard-1440");

      // Tab stays inside the panel in both directions.
      const inside = [];
      for (let i = 0; i < 8; i += 1) {
        await page.keyboard.press(i < 5 ? "Tab" : "Shift+Tab");
        inside.push(await page.evaluate((sel) => document.querySelector(sel).contains(document.activeElement), PANEL));
      }
      check("Tab and Shift+Tab stay inside the modal panel", inside.every(Boolean), inside);

      // Open the disclosure with the keyboard-independent API and confirm the JSON shows.
      const jsonAfter = await page.evaluate((sel) => {
        const d = document.querySelector(`${sel} details`);
        d.open = true;
        const pre = d.querySelector("pre");
        return Boolean(pre && pre.getClientRects().length && pre.textContent.trim().length > 2);
      }, PANEL);
      check("opening the disclosure reveals the original snapshot", jsonAfter, jsonAfter);

      // Escape closes one layer and clears ?item.
      await page.keyboard.press("Escape");
      await waitClosed(page);
      const afterEsc = await page.evaluate(() => ({ item: new URL(location.href).searchParams.get("item"), path: location.pathname }));
      check("Escape closes the panel and clears ?item", afterEsc.item === null && afterEsc.path === "/overview/dashboard", afterEsc);

      // Mouse open pushes one history entry; Back closes and stays on the route; focus returns.
      const chip = page.locator(".signal-chip[data-drawer-title]:visible").first();
      const chipId = await chip.getAttribute("data-drawer-item-id");
      const h0 = await page.evaluate(() => window.__pushCount);
      await chip.click();
      await waitOpen(page);
      const h1 = await page.evaluate(() => ({ len: window.__pushCount, item: new URL(location.href).searchParams.get("item") }));
      check("click open writes ?item and pushes one history entry", h1.len === h0 + 1 && h1.item === chipId, { h0, h1, chipId });
      await page.goBack();
      await waitClosed(page);
      const back = await page.evaluate(() => ({
        path: location.pathname,
        item: new URL(location.href).searchParams.get("item"),
        focusItem: document.activeElement && document.activeElement.getAttribute("data-drawer-item-id"),
      }));
      check("Back closes the panel and stays on the route", back.path === "/overview/dashboard" && back.item === null, back);
      check("focus returns to the opener after Back", back.focusItem === chipId, back);

      // Keyboard open on a native button behaves like a mouse open.
      await chip.focus();
      const h2 = await page.evaluate(() => window.__pushCount);
      await page.keyboard.press("Enter");
      await waitOpen(page);
      const h3 = await page.evaluate(() => window.__pushCount);
      check("Enter on an opener pushes one history entry", h3 === h2 + 1, { h2, h3 });
      await page.locator("#fdaiDrawerClose").click();
      await waitClosed(page);
      const closed = await page.evaluate(() => ({
        item: new URL(location.href).searchParams.get("item"),
        focusItem: document.activeElement && document.activeElement.getAttribute("data-drawer-item-id"),
      }));
      check("close button returns focus to the opener and clears ?item", closed.item === null && closed.focusItem === chipId, closed);

      // KPI card: Enter opens exactly once and Back closes it.
      const kpi = page.locator(".kpi-card[data-drawer-title]:visible").first();
      if (await kpi.count()) {
        await kpi.focus();
        const k0 = await page.evaluate(() => window.__pushCount);
        await page.keyboard.press("Enter");
        await waitOpen(page);
        const k1 = await page.evaluate(() => window.__pushCount);
        check("Enter on a KPI card pushes one history entry", k1 === k0 + 1, { k0, k1 });
        await page.goBack();
        await waitClosed(page);
        check("Back closes a keyboard-opened KPI panel", !(await drawerOpen(page)), null);
      } else {
        check("KPI card opener is present", false, "no visible .kpi-card[data-drawer-title]");
      }
      check("no page error during the interaction run", errors.length === 0, errors.slice(0, 3));
      await context.close();
    }

    // 2. Responsive: constrained desktop, then mobile.
    for (const [name, viewport] of [["w993", { width: 993, height: 641 }], ["w390", { width: 390, height: 844 }]]) {
      const { context, page, errors } = await newPage(viewport);
      await page.goto(deepLink, { waitUntil: "load" });
      await waitOpen(page);
      await page.waitForTimeout(400);
      const g = await geometry(page);
      measures[name] = g;
      check(`${name}: no page error`, errors.length === 0, errors.slice(0, 3));
      check(`${name}: panel fits the viewport`, g.rect[0] >= 0 && g.rect[0] + g.rect[2] <= g.viewport[0] + 1 && g.rect[3] <= g.viewport[1] + 1, g);
      check(`${name}: no horizontal overflow`, g.docOverflowX <= 0 && g.bodyOverflowX <= 0, g);
      check(`${name}: modal dialog`, g.ariaModal === "true", g);
      if (name === "w390") {
        check("w390: full-width sheet mode", g.mode === "sheet" && g.rect[2] >= g.viewport[0] - 1, g);
        check("w390: close target is at least 44px", g.close[0] >= 44 && g.close[1] >= 44, g.close);
      }
      await shot(page, `dashboard-${viewport.width}`);
      await page.keyboard.press("Escape");
      await waitClosed(page);
      check(`${name}: Escape closes`, !(await drawerOpen(page)), null);
      await context.close();
    }

    // 3. Reduced motion: no slide animation.
    {
      const { context, page } = await newPage({ width: 1440, height: 900 }, { reducedMotion: "reduce" });
      await page.goto(deepLink, { waitUntil: "load" });
      await waitOpen(page);
      const g = await geometry(page);
      measures.reducedMotion = { animationName: g.animationName, animationDuration: g.animationDuration };
      check("reduced motion disables the open animation", g.animationName === "none" || /^0(\.0+)?s$/.test(g.animationDuration) || parseFloat(g.animationDuration) <= 0.001, measures.reducedMotion);
      await context.close();
    }

    // 4. Other main menus load the same shell contract.
    measures.routes = {};
    for (const route of ["/operations/incidents", "/agents/agents", "/governance/rules"]) {
      const { context, page, errors } = await newPage({ width: 1440, height: 900 });
      await page.goto(origin + route, { waitUntil: "load" });
      await page.waitForTimeout(600);
      const info = await page.evaluate(() => {
        const close = document.getElementById("fdaiDrawerClose");
        const bd = document.getElementById("fdaiDrawerBackdrop");
        const visible = (el) => Boolean(el && el.getClientRects().length);
        return {
          closeLabel: close ? close.getAttribute("aria-label") : null,
          drawerHidden: bd ? bd.hidden : null,
          openers: Array.from(document.querySelectorAll("[data-drawer-title]")).filter(visible).length,
          kit: typeof window.FdaiDetailPanelKit,
          oldLabels: document.querySelectorAll('[aria-label="상세 드로어 닫기"], [aria-label="상세 사이드바 닫기"]').length,
          docOverflowX: document.documentElement.scrollWidth - innerWidth,
        };
      });
      let opened = null;
      if (info.openers > 0) {
        const opener = page.locator("[data-drawer-title]:visible").first();
        await opener.click();
        await page.waitForTimeout(500);
        opened = await page.evaluate(() => {
          const bd = document.getElementById("fdaiDrawerBackdrop");
          const inline = document.querySelector(".cs-inline-inspector:not([hidden]), [data-inline-inspector]:not([hidden])");
          const root = bd && !bd.hidden ? document.getElementById("fdaiDrawerPanel") : inline;
          return {
            surface: bd && !bd.hidden ? "drawer" : inline ? "inline" : "none",
            focusInside: Boolean(root && root.contains(document.activeElement)),
            item: new URL(location.href).searchParams.get("item"),
          };
        });
        await page.keyboard.press("Escape");
        await page.waitForTimeout(400);
        opened.afterEsc = await page.evaluate(() => {
          const bd = document.getElementById("fdaiDrawerBackdrop");
          return { drawerHidden: bd ? bd.hidden : null, item: new URL(location.href).searchParams.get("item") };
        });
      }
      measures.routes[route] = { ...info, opened, errors: errors.slice(0, 3) };
      check(`${route}: loads without page error`, errors.length === 0, errors.slice(0, 3));
      check(`${route}: unified close label and no legacy names`, info.closeLabel === "상세 패널 닫기" && info.oldLabels === 0, info);
      check(`${route}: no horizontal overflow`, info.docOverflowX <= 0, info.docOverflowX);
      if (opened && opened.surface !== "none") {
        check(`${route}: opened detail takes focus`, opened.focusInside, opened);
        check(`${route}: Escape closes the detail and clears ?item`, opened.afterEsc.drawerHidden !== false && opened.afterEsc.item === null, opened);
      }
      await shot(page, `route-${route.split("/")[1]}`);
      await context.close();
    }

    // 5. Sidebar: keyboard open moves focus in, Escape returns it, subtab-only panels are listed.
    {
      const { context, page, errors } = await newPage({ width: 1440, height: 900 });
      await page.goto(`${origin}/operations/incidents`, { waitUntil: "load" });
      await page.waitForTimeout(600);
      const RAIL = '#fdaiRail [data-rail-domain="operations"]';
      const state = () => page.evaluate((q) => {
        const btn = document.querySelector(q);
        const exp = document.getElementById("fdaiExplorer");
        const act = document.activeElement;
        return {
          expanded: btn ? btn.getAttribute("aria-expanded") : null,
          controls: btn ? btn.getAttribute("aria-controls") : null,
          open: Boolean(exp && !exp.hidden),
          focusInExplorer: Boolean(exp && act && exp.contains(act)),
          focusOnRail: act === btn,
          children: exp ? Array.from(exp.querySelectorAll(".explorer-link.is-child"), (a) => a.getAttribute("data-exp-panel")) : [],
          childHrefs: exp ? Array.from(exp.querySelectorAll(".explorer-link.is-child"), (a) => a.getAttribute("href")) : [],
          current: exp ? Array.from(exp.querySelectorAll('[aria-current="page"]'), (a) => a.getAttribute("data-exp-panel")) : [],
        };
      }, RAIL);
      const before = await state();
      await page.focus(RAIL);
      await page.keyboard.press("Enter");
      await page.waitForTimeout(300);
      const opened = await state();
      await page.keyboard.press("Escape");
      await page.waitForTimeout(300);
      const closed = await state();
      await page.click(RAIL);
      await page.waitForTimeout(300);
      const byMouse = await state();
      measures.sidebar = { before, opened, closed, byMouse, errors: errors.slice(0, 3) };
      check("sidebar: rail button exposes a collapsed popup", before.expanded === "false" && before.controls === "fdaiExplorer", before);
      check("sidebar: keyboard open expands and moves focus into the menu", opened.open && opened.expanded === "true" && opened.focusInExplorer, opened);
      check("sidebar: subtab-only panels are listed with links", opened.children.length >= 1 && opened.childHrefs.every((h) => typeof h === "string" && h.startsWith("/operations/")), opened.children);
      check("sidebar: exactly the open panel is aria-current page", opened.current.join(",") === "incidents", opened.current);
      check("sidebar: Escape collapses and returns focus to the rail button", !closed.open && closed.expanded === "false" && closed.focusOnRail, closed);
      check("sidebar: pointer open keeps focus on the rail button", byMouse.open && byMouse.expanded === "true" && !byMouse.focusInExplorer, byMouse);
      check("sidebar: no page error", errors.length === 0, errors.slice(0, 3));
      await shot(page, "sidebar-desktop");
      await context.close();
    }

    // 6. Narrow viewport: sidebar touch targets.
    {
      const { context, page, errors } = await newPage({ width: 390, height: 844 });
      await page.goto(`${origin}/operations/incidents`, { waitUntil: "load" });
      await page.waitForTimeout(600);
      const touch = await page.evaluate(() => {
        const box = (el) => { const r = el.getBoundingClientRect(); return [Math.round(r.width), Math.round(r.height)]; };
        const vis = (el) => Boolean(el && el.getClientRects().length);
        const rail = Array.from(document.querySelectorAll("#fdaiRail .rail-btn")).filter(vis);
        const opener = rail.find((b) => b.hasAttribute("data-rail-domain"));
        if (opener) opener.click();
        const exp = document.getElementById("fdaiExplorer");
        const links = exp ? Array.from(exp.querySelectorAll(".explorer-link, .explorer-more-btn, .icon-btn")).filter(vis) : [];
        return { rail: rail.map(box), links: links.map(box), docOverflowX: document.documentElement.scrollWidth - innerWidth };
      });
      measures.touch = touch;
      // The rail may be hidden on a narrow viewport; sizes are asserted for whatever is rendered.
      check("w390: rendered rail buttons are at least 44px", touch.rail.every(([w, h]) => w >= 44 && h >= 44), touch.rail);
      check("w390: rendered explorer links and controls are at least 44px tall", touch.links.every(([, h]) => h >= 44), touch.links);
      check("w390: sidebar causes no horizontal overflow", touch.docOverflowX <= 0, touch.docOverflowX);
      check("w390 sidebar: no page error", errors.length === 0, errors.slice(0, 3));
      await shot(page, "sidebar-390");
      await context.close();
    }
    // 7. Floating drawer anatomy on a narrow viewport.
    {
      const { context, page, errors } = await newPage({ width: 390, height: 844 });
      await page.goto(`${origin}/operations/incidents`, { waitUntil: "load" });
      await page.waitForTimeout(600);
      const float = await page.evaluate(() => {
        if (typeof window.fdaiOpenFloatingDrawer !== "function") return null;
        window.fdaiOpenFloatingDrawer({ title: "T", meta: "m", body: "b", footerLinks: [{ href: "/operations/incidents?item=i-1", label: "A" }, { href: "javascript:alert(1)", label: "X" }, { href: "/governance/rules", label: "B" }] });
        const vis = (el) => Boolean(el && el.getClientRects().length);
        const act = document.getElementById("fdaiFloatDrawerActions");
        const foot = document.getElementById("fdaiFloatDrawerFoot");
        const top = (el) => (vis(el) ? el.getBoundingClientRect().top : -1);
        const links = act ? Array.from(act.querySelectorAll("a")).filter(vis) : [];
        return {
          order: [top(document.getElementById("fdaiFloatDrawerBody")), top(act), top(foot)],
          hrefs: links.map((a) => a.getAttribute("href")),
          accents: links.filter((a) => a.classList.contains("cs-btn-accent")).length,
          linkHeights: links.map((a) => Math.round(a.getBoundingClientRect().height)),
          footIds: foot ? Array.from(foot.querySelectorAll("button, a")).filter(vis).map((el) => el.id) : [],
          footAccents: foot ? foot.querySelectorAll(".cs-btn-accent").length : -1,
          copyHidden: (document.getElementById("fdaiFloatDrawerCopyLink") || {}).hidden,
          overflowX: document.documentElement.scrollWidth - innerWidth,
        };
      });
      measures.float = float;
      const f = float || { order: [-1, -1, -1], hrefs: [], linkHeights: [], footIds: [] };
      check("float: body, next actions and foot render in order", f.order[0] >= 0 && f.order[0] < f.order[1] && f.order[1] < f.order[2], float);
      check("float: unsafe link dropped, deep link kept, one primary", f.hrefs.join("|") === "/operations/incidents?item=i-1|/governance/rules" && f.accents === 1, float);
      check("float: footer keeps only ask-chat and close without a second accent", f.footIds.join(",") === "fdaiFloatDrawerAsk,fdaiFloatDrawerDismiss" && f.footAccents === 0, float);
      check("float: action links are 44px touch targets without overflow", f.linkHeights.length === 2 && f.linkHeights.every((h) => h >= 44) && f.overflowX <= 0, float);
      check("float: no copy tool without a deep-linkable item", f.copyHidden === true, float);
      check("float: no page error", errors.length === 0, errors.slice(0, 3));
      await shot(page, "float-390");
      await context.close();
    }
  } catch (err) {
    check("scenario run completed", false, String(err && err.stack ? err.stack : err).slice(0, 600));
  } finally {
    await browser.close();
    server.close();
  }

  const failed = checks.filter((c) => !c.ok);
  console.log(JSON.stringify({
    status: failed.length ? "fail" : "pass",
    browser: `chromium ${browser.version()}`,
    total: checks.length,
    passed: checks.length - failed.length,
    failed,
    measures,
  }, null, 1));
  return failed.length ? 1 : 0;
}

module.exports = { run };
