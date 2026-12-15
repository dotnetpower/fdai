/**
 * Phase 5 Premium Right-Panel Verification Suite:
 * - Unit tests for 37-archetype 1:1 parity, 12-chart parity, WCAG 2.1 contrast & auto-fix,
 *   CJK overflow meter, 5-pillar Readiness Score, Copy-Guard 1-click Auto-Fix, and /api/preview qaSummary
 * - Live Playwright Chromium SPA E2E across all 5 Phases + UI invariants (neutral borders, transparent AI replies, 0 console errors)
 */
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { buildScenesFromIr, listRegisteredArchetypes } from "../src/archetypes/renderers.mjs";
import { createStudioServer } from "../src/server.mjs";
import { THEMES } from "../src/themes.mjs";
import { ARCHETYPE_KEYS, searchArchetypes } from "../web/js/archetype-meta.js";
import {
  autoFixContrastTextColor,
  contrastGrade,
  readThemeColor,
  wcagContrastRatio,
  writeThemeColor,
} from "../web/js/design-tokens-editor.js";
import { autoFixCopyFinding, computeReadinessScore } from "../web/js/guard-autofix.js";
import { NATIVE_CHART_TYPES } from "../web/js/inspector-chart-table.js";
import { estimateCjkFillRatio } from "../web/js/inspector-rich-editors.js";

const STUDIO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const REPO_ROOT = resolve(STUDIO_ROOT, "../..");
const HTTP_PREFIX = "http:" + String.fromCharCode(47, 47);

test("RP-UNIT-01: Right-panel archetype catalog has exact 37/37 1:1 parity with registered engine archetypes", () => {
  const registered = [...listRegisteredArchetypes()].sort();
  const catalog = [...ARCHETYPE_KEYS].sort();
  assert.equal(catalog.length, 37, `Expected 37 catalog archetypes, got ${catalog.length}`);
  assert.deepEqual(catalog, registered, "Right-panel archetype-meta.js must match ARCHETYPE_MAP 1:1");

  const ganttMatches = searchArchetypes("간트", "all");
  assert.ok(ganttMatches.includes("gantt-schedule"), "Korean search '간트' must find gantt-schedule");
  const kpiOnly = searchArchetypes("", "kpi");
  assert.ok(kpiOnly.includes("bento-kpi") && !kpiOnly.includes("cover"), "Category filter 'kpi' must isolate KPI archetypes");
});

test("RP-UNIT-02: Native chart switcher covers all 12 OOXML/HTML engine chart types", () => {
  const ids = NATIVE_CHART_TYPES.map((t) => t.id);
  const expected = [
    "bar",
    "hbar",
    "stacked-bar",
    "stacked-bar-100",
    "line",
    "area",
    "pie",
    "doughnut",
    "gauge",
    "scatter",
    "radar",
    "combo",
  ];
  assert.deepEqual(ids, expected, "NATIVE_CHART_TYPES must match all 12 OOXML/HTML chart types");
});

test("RP-UNIT-03: WCAG 2.1 contrast calculation, auto-contrast fix, CJK overflow meter, Readiness Score & Copy-Guard Auto-Fix", () => {
  const high = wcagContrastRatio("0F172A", "FFFFFF");
  assert.ok(high >= 15, `Expected dark-on-white contrast >= 15, got ${high}`);
  assert.equal(contrastGrade(high).label, "AAA");

  const low = wcagContrastRatio("CBD5E1", "FFFFFF");
  assert.ok(low < 3, `Expected low contrast < 3, got ${low}`);
  assert.equal(contrastGrade(low).status, "err");

  const fixedDark = autoFixContrastTextColor("0F172A");
  assert.ok(wcagContrastRatio(fixedDark, "0F172A") >= 10, "Auto-contrast on dark bg must pick high-contrast light text");
  const fixedLight = autoFixContrastTextColor("FFFFFF");
  assert.ok(wcagContrastRatio(fixedLight, "FFFFFF") >= 10, "Auto-contrast on light bg must pick high-contrast dark text");

  const koMeter = estimateCjkFillRatio("가나다라마바사아자차카타파하가나다라마바사아자차", 3.0, 0.5, 18);
  const enMeter = estimateCjkFillRatio("abcdefghijklmnopqrstuvwx", 3.0, 0.5, 18);
  assert.ok(koMeter.weightedChars > enMeter.weightedChars, "CJK text must carry higher visual width weight than Latin");

  const ir = {
    slides: [{ title: "완벽한 100% 보장 클라우드 운영", subtitle: "혁명적 운영 자동화" }],
  };
  const fixedCount = autoFixCopyFinding(ir, { slideIndex: 0, matched: "100% 보장", suggestion: "목표 수준 지원" });
  assert.ok(fixedCount >= 1, "Auto-fix must replace flagged copy term");
  assert.ok(!ir.slides[0].title.includes("100% 보장"), "Flagged term must be removed after auto-fix");

  const score = computeReadinessScore({
    factReport: { passed: true, findings: [] },
    copyReport: { findings: [] },
    qaSummary: { totalDefects: 0, totalContrastIssues: 0, factsFreshness: { staleCount: 0 } },
    facts: { mttr: 5 },
  });
  assert.equal(score.total, 100, "Clean deck with facts must score 100/100 readiness");

  // Hardening regression: real theme.palette read/write & buildScenesFromIr elementOverrides + masterFooter
  const clonedTheme = structuredClone(THEMES["copilot-luminous"]);
  assert.equal(readThemeColor(clonedTheme, "accent", "000000"), "03A1D8", "Must read real palette.accent1 from built-in theme");
  writeThemeColor(clonedTheme, "accent", "#0F766E");
  assert.equal(clonedTheme.palette.accent1, "0F766E", "Writing accent token must mutate theme.palette.accent1");

  const scenes = buildScenesFromIr(
    {
      meta: { title: "Override Probe", masterFooter: "Master Footer 2026" },
      slides: [
        {
          id: "s1",
          archetype: "dark-statement",
          title: "Hello",
          elementOverrides: { "s1-p0": { x: 1.5, y: 1.25, w: 6.5, h: 1.1 } },
        },
      ],
    },
    clonedTheme,
  );
  assert.equal(scenes[0].primitives[0].x, 1.5, "buildScenesFromIr must apply slide.elementOverrides.x");
  assert.equal(scenes[0].primitives[0].y, 1.25, "buildScenesFromIr must apply slide.elementOverrides.y");
  const hasMasterFooter = scenes[0].primitives.some((p) => JSON.stringify(p).includes("Master Footer 2026"));
  assert.equal(hasMasterFooter, true, "buildScenesFromIr must propagate ir.meta.masterFooter");
});

test("RP-E2E-04: Live SPA Playwright Chromium E2E verifies Phases 1-5, /api/preview qaSummary, UI invariants & 0 console errors", async () => {
  const { chromium } = createRequire(join(REPO_ROOT, "console/package.json"))("playwright");
  const server = createStudioServer({});
  await new Promise((resolveFn) => server.listen(0, "127.0.0.1", resolveFn));
  const { port } = server.address();
  const baseUrl = `${HTTP_PREFIX}127.0.0.1:${port}`;

  // Verify server /api/preview returns qaSummary payload
  const previewResp = await fetch(`${baseUrl}/api/preview`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      ir: {
        meta: { title: "QA Summary Probe", aspectRatio: "16:9" },
        theme: "copilot-luminous",
        slides: [{ id: "s1", archetype: "cover", title: "Autonomous Operations" }],
      },
      facts: { asOf: new Date().toISOString(), mttr: { value: 5, source: "telemetry" } },
    }),
  });
  const previewData = await previewResp.json();
  assert.equal(previewData.ok, true);
  assert.ok(previewData.qaSummary && typeof previewData.qaSummary.totalDefects === "number", "/api/preview must return qaSummary");

  const browser = await chromium.launch({ headless: true });
  try {
    const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
    const pageErrors = [];
    const consoleErrors = [];
    page.on("pageerror", (err) => pageErrors.push(String(err)));
    page.on("console", (msg) => {
      if (msg.type() === "error") consoleErrors.push(msg.text());
    });

    await page.goto(`${baseUrl}/decks/sample-fdai-keynote`, { waitUntil: "networkidle" });
    await page.waitForSelector("#slideHost .ps-slide", { timeout: 10000 });

    // Phase 1: Resizer handle, sticky breadcrumb, property search, 37-archetype picker, aspect ratio
    const resizerBox = await page.locator("#rightPanelResizer").boundingBox();
    assert.ok(resizerBox && resizerBox.width >= 5, "Right-panel drag resizer must be mounted");
    await page.mouse.move(resizerBox.x + 3, resizerBox.y + 120);
    await page.mouse.down();
    await page.mouse.move(resizerBox.x - 60, resizerBox.y + 120, { steps: 4 });
    await page.mouse.up();
    const resizedW = await page.evaluate(() => Math.round(document.getElementById("rightPanel").getBoundingClientRect().width));
    assert.ok(resizedW >= 380, `Dragging resizer left must widen right panel (got ${resizedW}px)`);

    await page.locator("#rightPanelResizer").dblclick();
    const resetW = await page.evaluate(() => Math.round(document.getElementById("rightPanel").getBoundingClientRect().width));
    assert.ok(Math.abs(resetW - 360) <= 6, `Double-clicking resizer must reset width near 360px (got ${resetW}px)`);

    const crumbText = await page.locator("#rpBreadcrumb").textContent();
    assert.ok(crumbText && crumbText.includes("#1"), "Sticky breadcrumb must display active slide #1");

    await page.click("#toggleArchPickerBtn");
    const totalTiles = await page.locator("#archPickerGrid .arch-tile").count();
    assert.equal(totalTiles, 37, "Archetype picker must expose all 37 registered archetypes");
    await page.fill("#archSearchInput", "간트");
    const ganttCount = await page.locator("#archPickerGrid .arch-tile").count();
    assert.equal(ganttCount, 1, "Archetype search '간트' must narrow to gantt-schedule");
    await page.fill("#archSearchInput", "");
    await page.click("#toggleArchPickerBtn");

    await page.selectOption("#fieldAspectRatio", "4:3");
    assert.equal(await page.locator("#fieldAspectRatio").inputValue(), "4:3");
    await page.selectOption("#fieldAspectRatio", "16:9");

    // Phase 2: Layer Tree selection -> Scrubbable Geometry + Align + CJK Meter
    const layerRows = page.locator("#slideElementsQuickList .rp-layer-row");
    const layerCount = await layerRows.count();
    assert.ok(layerCount >= 1, "Layer tree must list selectable slide elements");
    await layerRows.first().click();
    await page.waitForSelector("#elGeomProHost .rp-scrub-input", { timeout: 3000 });
    assert.equal(await page.locator("#elGeomProHost .rp-align-btn").count(), 8, "Element inspector must expose 8-way align/distribute bar");
    await page.click("#deselectElBtn");

    // Phase 3: Motion Gantt & Design Token Studio + Live WCAG Contrast + 2-slide Preview
    const ganttPresets = await page.locator("[data-gantt-stagger]").count();
    assert.ok(ganttPresets >= 4, "Motion timeline must expose interactive Gantt stagger presets");
    await page.click('[data-insp-tab="design"]');
    await page.waitForSelector("#designTokenStudioHost .rp-dual-preview", { timeout: 3000 });
    assert.equal(await page.locator("#designTokenStudioHost [data-token-color]").count(), 6, "Design Token Studio must render 6 interactive color tokens");
    assert.ok((await page.locator("#designTokenStudioHost .rp-wcag-row").count()) >= 3, "Design Token Studio must show live WCAG contrast rows");

    // Phase 4: Guard 5-Pillar Readiness Scoreboard + Facts Binder + AI Slash/Diff + UI Invariants
    await page.click('[data-insp-tab="guard"]');
    await page.waitForSelector("#guardProDashboardHost .rp-score-big", { timeout: 3000 });
    assert.equal(await page.locator("#guardProDashboardHost .rp-pillar-chip").count(), 5, "Guard scoreboard must show all 5 readiness pillars");

    await page.click('[data-insp-tab="ai"]');
    await page.waitForSelector("#copilotInput", { timeout: 3000 });
    await page.fill("#copilotInput", "/");
    await page.waitForSelector("#rpSlashMenu:not(.hidden)", { timeout: 2000 });
    await page.fill("#copilotInput", "/copy");
    await page.click("#sendCopilotBtn");
    await page.waitForSelector(".rp-diff-card", { timeout: 3000 });

    // Verify UI invariants: transparent AI assistant bubble, subtle neutral user bubble, no colored left/top card rails
    const uiCheck = await page.evaluate(() => {
      const userBubble = document.querySelector(".copilot-msg.user .copilot-msg-text");
      const aiBubble = document.querySelector(".copilot-msg.assistant .copilot-msg-text");
      const cards = [...document.querySelectorAll("#rightPanel .insp-card")];
      const thickRailCard = cards.find((c) => {
        const s = getComputedStyle(c);
        return parseFloat(s.borderLeftWidth) > 1.5 || parseFloat(s.borderTopWidth) > 1.5;
      });
      return {
        userBg: userBubble ? getComputedStyle(userBubble).backgroundColor : "none",
        aiBg: aiBubble ? getComputedStyle(aiBubble).backgroundColor : "none",
        hasThickRail: Boolean(thickRailCard),
      };
    });
    assert.equal(uiCheck.aiBg, "rgba(0, 0, 0, 0)", `AI assistant reply must have transparent background, got ${uiCheck.aiBg}`);
    assert.notEqual(uiCheck.userBg, "rgba(0, 0, 0, 0)", "User prompt bubble must keep a subtle neutral background fill");
    assert.equal(uiCheck.hasThickRail, false, "Inspector cards must use neutral thin borders (no colored left/top rails)");

    await page.click('.rp-diff-card [data-apply-diff="1"]');
    await page.waitForSelector(".rp-undo-banner", { timeout: 2000 });
    await page.click('.rp-undo-banner [data-inline-undo="1"]');

    // Phase 5: Ultrawide Dual-Dock & ARIA Roving Tabindex
    await page.setViewportSize({ width: 1720, height: 960 });
    await page.click('[data-insp-tab="props"]');
    await page.click("#rpDualDockBtn");
    const dualActive = await page.evaluate(() => {
      const rp = document.getElementById("rightPanel");
      const aiDisplay = getComputedStyle(document.getElementById("insp-ai")).display;
      return { hasClass: rp.classList.contains("is-dual-dock"), aiDisplay };
    });
    assert.equal(dualActive.hasClass, true, "Dual-Dock button must enable .is-dual-dock on >=1680px viewport");
    assert.equal(dualActive.aiDisplay, "flex", "Dual-Dock must render AI pane side-by-side alongside Props pane");

    await page.focus('[data-insp-tab="props"]');
    await page.keyboard.press("ArrowRight");
    const focusedTab = await page.evaluate(() => document.activeElement?.getAttribute("data-insp-tab"));
    assert.equal(focusedTab, "design", "ARIA roving tabindex ArrowRight must move focus from props to design tab");

    assert.deepEqual(pageErrors, [], `Unexpected page errors: ${pageErrors.join("; ")}`);
    assert.deepEqual(consoleErrors, [], `Unexpected console errors: ${consoleErrors.join("; ")}`);
  } finally {
    await browser.close();
    await new Promise((resolveFn) => server.close(resolveFn));
  }
});
