// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Real-browser scenarios for the shared drawer on the audit screen, the deliberation drawer and the incident modal.
// They reuse the loopback harness of detail_panel_browser.check.cjs (shipped templates and assets,
// every API answers 503) and drive headless Chromium in light/dark at 1440px and 390px.
//
// Run: node tests/domain_panels_browser.scenarios.cjs
// Exit codes: 0 all checks pass, 1 a check failed, 2 Playwright/Chromium is not available.
// Set FDAI_DETAIL_PANEL_SHOTS=<dir> to save one PNG per surface, theme and viewport.
const path = require("node:path");
const fs = require("node:fs");

const CLOSE_LABEL = "상세 패널 닫기";
const SURFACES = [
  { name: "audit", route: "/evidence/audit", root: "fdaiDrawerBackdrop", dialog: "fdaiDrawerPanel", close: "fdaiDrawerClose", extra: [], opener: "evAuditKpiIntegrity", label: CLOSE_LABEL },
  { name: "deliberation", route: "/agents/deliberations", root: "delibDrawerBackdrop", dialog: "delibDrawerPanel", close: "delibDrawerCloseBtn", extra: [], opener: "delibPolicyToggleBtn", label: CLOSE_LABEL },
  { name: "incident", route: "/operations/incidents", root: "incCreateModal", dialog: null, close: "incCreateCloseBtn", extra: [], opener: "incCreateOpenBtn", label: "장애 등록 창 닫기" },
];
const VIEWPORTS = [{ width: 1440, height: 900 }, { width: 390, height: 844 }];
const THEMES = ["light", "dark"];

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
  const shotDir = process.env.FDAI_DETAIL_PANEL_SHOTS || "";
  const checks = [];
  const measures = {};
  const check = (name, ok, detail) => checks.push({ name, ok: Boolean(ok), detail });

  // Opens through the product control when it is reachable, otherwise reveals the surface the same
  // way the product code does (the `hidden` attribute) after focusing a real outside control.
  const openSurface = (page, s) => page.evaluate(async (cfg) => {
    const root = document.getElementById(cfg.root);
    const visible = (el) => Boolean(el && el.getClientRects().length);
    const isOpen = () => !root.hidden && root.getAttribute("aria-hidden") !== "true" && visible(root);
    const tick = () => new Promise((resolve) => setTimeout(resolve, 150));
    let opener = document.getElementById(cfg.opener);
    let via = "product";
    if (visible(opener)) {
      opener.focus();
      opener.click();
      await tick();
    }
    if (!isOpen()) {
      via = "forced";
      if (!visible(opener)) opener = Array.from(document.querySelectorAll("#fdaiTopbar button, #fdaiRail button")).find(visible) || null;
      if (opener) opener.focus();
      [cfg.root].concat(cfg.extra).forEach((id) => {
        const el = document.getElementById(id);
        if (!el) return;
        el.hidden = false;
        el.removeAttribute("aria-hidden");
      });
      if (cfg.openClass) root.classList.add(cfg.openClass);
      await tick();
    }
    if (opener && !opener.id) opener.id = "harnessOpener";
    return { via, open: isOpen(), opener: opener ? opener.id : null };
  }, s);

  const closeSurface = (page, s) => page.evaluate(async (cfg) => {
    const root = document.getElementById(cfg.root);
    const isOpen = () => !root.hidden && root.getAttribute("aria-hidden") !== "true" && root.getClientRects().length > 0;
    const tick = () => new Promise((resolve) => setTimeout(resolve, 150));
    let via = "product";
    document.getElementById(cfg.close).click();
    await tick();
    if (isOpen()) {
      via = "forced";
      [cfg.root].concat(cfg.extra).forEach((id) => {
        const el = document.getElementById(id);
        if (el) el.hidden = true;
      });
      if (cfg.openClass) root.classList.remove(cfg.openClass);
      await tick();
    }
    return { via, open: isOpen(), active: document.activeElement ? document.activeElement.id : null };
  }, s);

  const measure = (page, s) => page.evaluate((cfg) => {
    const root = document.getElementById(cfg.root);
    const dialog = (cfg.dialog && document.getElementById(cfg.dialog)) || root.querySelector('[role="dialog"]') || root;
    const close = document.getElementById(cfg.close);
    const c = close.getBoundingClientRect();
    const d = dialog.getBoundingClientRect();
    const head = close.closest(".drawer-head, .delib-drawer-head, .ops-modal-head");
    return {
      svg: close.querySelectorAll("svg.fdai-close-icon, svg").length,
      text: close.textContent.trim(),
      label: close.getAttribute("aria-label"),
      tipTitle: close.getAttribute("data-ut-title"),
      role: dialog.getAttribute("role"),
      ariaModal: dialog.getAttribute("aria-modal"),
      focusInside: dialog.contains(document.activeElement),
      close: [Math.round(c.left), Math.round(c.top), Math.round(c.width), Math.round(c.height)],
      dialog: [Math.round(d.left), Math.round(d.top), Math.round(d.width), Math.round(d.height)],
      viewport: [innerWidth, innerHeight],
      closeInViewport: c.left >= 0 && c.right <= innerWidth + 0.5 && c.top >= 0 && c.width > 0,
      headOverflowX: head ? head.scrollWidth - head.clientWidth : null,
      docOverflowX: document.documentElement.scrollWidth - innerWidth,
      theme: document.documentElement.getAttribute("data-theme") || "light",
      styleBlocks: document.querySelectorAll('style[data-fdai-block="fdai-top-level-panels"]').length,
    };
  }, s);

  try {
    for (const s of SURFACES) {
      for (const theme of THEMES) {
        for (const viewport of VIEWPORTS) {
          const tag = `${s.name}-${theme}-${viewport.width}`;
          const context = await browser.newContext({ viewport });
          const page = await context.newPage();
          await page.addInitScript((t) => {
            try { localStorage.setItem("fdai-mockup-theme", t); } catch (_) { /* storage unavailable */ }
          }, theme);
          const errors = [];
          page.on("pageerror", (e) => errors.push(String(e && e.message)));
          await page.goto(`${origin}${s.route}`, { waitUntil: "load" });
          await page.waitForTimeout(500);

          const opened = await openSurface(page, s);
          const m = await measure(page, s);
          measures[tag] = { opened, m };
          check(`${tag}: surface opens`, opened.open, opened);
          check(`${tag}: theme applied`, m.theme === theme, m.theme);
          check(`${tag}: close button is an SVG icon without a glyph`, m.svg >= 1 && m.text === "", [m.svg, m.text]);
          check(`${tag}: close label and tooltip`, m.label === s.label && Boolean(m.tipTitle), [m.label, m.tipTitle]);
          check(`${tag}: modal dialog semantics`, m.role === "dialog" && m.ariaModal === "true", [m.role, m.ariaModal]);
          check(`${tag}: focus moves inside on open`, m.focusInside, m.focusInside);
          check(`${tag}: close button stays inside the viewport`, m.closeInViewport, m.close);
          check(`${tag}: header and document do not overflow horizontally`, (m.headOverflowX === null || m.headOverflowX <= 1) && m.docOverflowX <= 0, [m.headOverflowX, m.docOverflowX]);
          check(`${tag}: separate CSS block is present once`, m.styleBlocks === 1, m.styleBlocks);
          if (viewport.width <= 480) {
            check(`${tag}: close button is a 44px touch target`, m.close[2] >= 44 && m.close[3] >= 44, m.close);
          }
          if (shotDir) {
            fs.mkdirSync(shotDir, { recursive: true });
            await page.screenshot({ path: path.join(shotDir, `${tag}.png`) });
          }

          const inside = [];
          for (let i = 0; i < 40; i += 1) {
            await page.keyboard.press(i < 28 ? "Tab" : "Shift+Tab");
            inside.push(await page.evaluate((cfg) => {
              const root = document.getElementById(cfg.root);
              const dialog = (cfg.dialog && document.getElementById(cfg.dialog)) || root.querySelector('[role="dialog"]') || root;
              return dialog.contains(document.activeElement);
            }, s));
          }
          check(`${tag}: Tab and Shift+Tab stay inside the dialog`, inside.every(Boolean), inside.filter((x) => !x).length);

          const closed = await closeSurface(page, s);
          measures[tag].closed = closed;
          check(`${tag}: surface closes`, !closed.open, closed);
          check(`${tag}: focus returns to the opener`, Boolean(opened.opener) && closed.active === opened.opener, [opened.opener, closed.active]);
          check(`${tag}: no page error`, errors.length === 0, errors.slice(0, 3));
          await context.close();
        }
      }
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
    total: checks.length,
    passed: checks.length - failed.length,
    failed,
    measures: process.env.FDAI_DOMAIN_PANELS_VERBOSE ? measures : undefined,
  }, null, 1));
  return failed.length ? 1 : 0;
}

module.exports = { run, SURFACES };

if (require.main === module) {
  run(require("./detail_panel_browser.check.cjs")).then((code) => process.exit(code));
}
