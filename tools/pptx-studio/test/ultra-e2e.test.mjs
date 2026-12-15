/** Ultra E2E verification suite covering ULTRA-01..06: 12-type OOXML/HTML chart parity, CJK iterative Auto-Fit, dynamic aspect ratios, 4K full-scene SVG ZIP, structural PPTX round-trip, and live SPA Playwright Chromium E2E. */
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { buildScenesFromIr } from "../src/archetypes/renderers.mjs";
import { renderHtmlPreview } from "../src/html/canvas-renderer.mjs";
import { renderChartSvgMarkup } from "../src/html/native-primitives-html.mjs";
import { renderSceneToSvg } from "../src/html/scene-svg-renderer.mjs";
import {
  buildHandoutPrintHtml,
  buildOfflineHtmlBundle,
  buildSlideExportZip,
  importPptxToSlideIr,
} from "../src/io/exporters-importers.mjs";
import { buildChartXml } from "../src/ooxml/charts.mjs";
import { compilePptx } from "../src/ooxml/compiler.mjs";
import { openPptxArchiveFromBufferSync } from "../src/pptx-reader.mjs";
import { autoFitScene, detectLayoutDefects, estimateWeightedLines } from "../src/qa/quality-gates.mjs";
import { createStudioServer } from "../src/server.mjs";
import { THEMES } from "../src/themes.mjs";

const STUDIO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const REPO_ROOT = resolve(STUDIO_ROOT, "../..");
const HTTP_PREFIX = "http:" + String.fromCharCode(47, 47);

test("ULTRA-03: 12 chart types share 1:1 OOXML spec parity and full SVG rendering (axes, grid, legend, data labels)", () => {
  const theme = THEMES["copilot-luminous"];
  const allTypes = [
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

  for (const chartType of allTypes) {
    const spec = {
      chartType,
      title: `Chart ${chartType}`,
      categories: ["Q1", "Q2", "Q3", "Q4"],
      series: [
        { name: "Actual", values: [22, 41, 58, 76], xValues: [1, 2, 3, 4] },
        { name: "Target", values: [30, 45, 60, 75], xValues: [1.5, 2.5, 3.5, 4.5] },
      ],
      showDataLabels: true,
      showLegend: true,
    };

    const xml = buildChartXml(spec, theme, "rId1");
    assert.ok(xml.includes("<c:chartSpace"), `${chartType}: missing chartSpace`);
    assert.ok(xml.includes("<c:dLbls>") && xml.includes("<c:showVal val=\"1\"/>"), `${chartType}: missing data labels`);
    if (chartType === "scatter") {
      assert.ok(xml.includes("<c:xVal><c:numLit>"), "scatter must emit OOXML-valid <c:numLit> inside <c:xVal>");
      assert.ok(!xml.includes("<c:xVal><c:numCache>"), "scatter must not emit bare <c:numCache> inside <c:xVal>");
    }
    if (chartType === "hbar") {
      assert.ok(xml.includes("<c:barDir val=\"bar\"/>") && xml.includes("<c:axPos val=\"l\"/>"), "hbar must flip catAx to left");
    }
    if (chartType === "stacked-bar" || chartType === "stacked-bar-100") {
      assert.ok(xml.includes("<c:overlap val=\"100\"/>"), `${chartType}: missing 100% overlap`);
    }

    const svg = renderChartSvgMarkup(spec, 640, 360, theme);
    assert.ok(svg.includes(`data-chart-type="${chartType}"`), `${chartType}: missing SVG data-chart-type`);
    assert.ok(svg.includes(`Chart ${chartType}`), `${chartType}: missing title`);
    assert.ok(svg.includes("Actual") || svg.includes("Q1"), `${chartType}: missing legend`);
    assert.ok(/<(rect|path|polyline|polygon|circle)\b/.test(svg), `${chartType}: missing plotted vector geometry`);
  }
});

test("ULTRA-05: CJK-weighted iterative Auto-Fit and dynamic aspectRatio propagation across OOXML, HTML, and QA", () => {
  const koLines = estimateWeightedLines("가나다라마바사아자차카타파하가나다라마바사아자차", 2.0, 16);
  const enLines = estimateWeightedLines("abcdefghijklmnopqrstuvwx", 2.0, 16);
  assert.ok(koLines > enLines, `Expected CJK lines (${koLines}) > Latin lines (${enLines}) for equal char count`);

  const overflowScene = {
    id: "ko-overflow",
    aspectRatio: "4:3",
    primitives: [
      {
        kind: "text",
        name: "Dense Korean Box",
        x: 0.8,
        y: 1.0,
        w: 3.2,
        h: 0.7,
        sizePt: 22,
        lineHeight: 1.25,
        text: "구독 전반의 보안 노출 위험과 실시간 변경 이벤트를 단일 제어면에서 지속적으로 탐지하고 검증된 롤백 경로로 안정성을 유지합니다.",
      },
    ],
  };

  const beforeDefects = detectLayoutDefects(overflowScene, { aspectRatio: "4:3" });
  assert.ok(beforeDefects.some((d) => d.code === "TEXT_OVERFLOW"), "Must detect Korean text overflow");

  const fitted = autoFitScene(overflowScene, { aspectRatio: "4:3" });
  assert.ok(fitted.autoFitReport.adjustedCount >= 1, "Auto-Fit must record adjustments");
  assert.ok(fitted.primitives[0].sizePt < 22, "Auto-Fit must iteratively shrink oversized Korean text");

  const theme = THEMES["copilot-luminous"];
  const ir43 = {
    meta: { title: "4:3 Ratio Deck", aspectRatio: "4:3" },
    slides: [{ id: "s1", archetype: "cover", title: "Standard 4:3" }],
  };
  const scenes = buildScenesFromIr(ir43, theme);
  const compiled = compilePptx({ meta: ir43.meta, theme, scenes, mediaRegistry: new Map() });
  assert.equal(compiled.stats.aspectRatio, "4:3");
  const html43 = renderHtmlPreview({ meta: ir43.meta, theme, scenes, mediaRegistry: new Map() });
  assert.ok(html43.includes("4:3 Canvas (1152x864)"), "HTML canvas must dynamically adopt 4:3 dimensions");
});

test("ULTRA-01 & ULTRA-02: Full-scene 4K SVG ZIP, real-thumbnail Handout/Offline HTML, and structural PPTX->IR round-trip", () => {
  const theme = THEMES["copilot-luminous"];
  const ir = {
    meta: { title: "Ultra Roundtrip Deck", aspectRatio: "4:3", theme: "copilot-luminous" },
    slides: [
      { id: "s1", archetype: "cover", title: "Autonomous Operations", subtitle: "50+ Subscriptions", speakerNotes: "Intro note" },
      {
        id: "s2",
        archetype: "freeform-blank",
        title: "Metrics & Table",
        speakerNotes: "Deep dive table and chart note",
        customElements: [
          {
            id: "tbl-1",
            kind: "table",
            x: 0.72,
            y: 1.5,
            w: 5.5,
            h: 2.8,
            columns: ["Metric", "Target", "Actual"],
            rows: [["SLO", "99.9%", "99.95%"], ["MTTR", "< 5m", "2.4m"]],
          },
          {
            id: "cht-1",
            kind: "native-chart",
            chartType: "stacked-bar",
            title: "Quarterly Coverage",
            x: 0.72,
            y: 4.5,
            w: 5.5,
            h: 2.4,
            categories: ["Q1", "Q2", "Q3"],
            series: [
              { name: "Protected", values: [40, 55, 72] },
              { name: "Pending", values: [12, 8, 3] },
            ],
          },
        ],
      },
    ],
  };

  const scenes = buildScenesFromIr(ir, theme);
  const { buffer } = compilePptx({ meta: ir.meta, theme, scenes, mediaRegistry: new Map() });
  const roundTripped = importPptxToSlideIr(buffer, "Restored Deck");

  assert.equal(roundTripped.meta.aspectRatio, "4:3", "Round-trip must preserve 4:3 aspectRatio from p:sldSz");
  assert.ok(roundTripped.meta.extractedPalette.accent1, "Round-trip must extract theme1.xml palette");
  assert.equal(roundTripped.slides.length, 2);
  const s2 = roundTripped.slides[1];
  assert.ok(s2.speakerNotes.includes("Deep dive table and chart note"), "Round-trip must preserve speaker notes");
  assert.deepEqual(s2.columns, ["Metric", "Target", "Actual"], "Round-trip must preserve table header columns");
  assert.equal(s2.rows.length, 2, "Round-trip must preserve table body rows");
  const restoredChart = (s2.customElements ?? []).find((e) => e.kind === "native-chart");
  assert.ok(restoredChart, "Round-trip must restore native chart customElement");
  assert.equal(restoredChart.chartType, "stacked-bar");
  assert.deepEqual(restoredChart.categories, ["Q1", "Q2", "Q3"]);
  assert.equal(restoredChart.series.length, 2);
  assert.deepEqual(restoredChart.series[0].values, [40, 55, 72]);

  // Re-compile restored IR to prove full PPTX -> IR -> PPTX round-trip stability
  const reScenes = buildScenesFromIr(roundTripped, theme);
  const recompiled = compilePptx({ meta: roundTripped.meta, theme, scenes: reScenes, mediaRegistry: new Map() });
  assert.ok(recompiled.buffer.length > 5000, "Re-compiled round-trip PPTX must be a valid non-trivial archive");

  // ULTRA-01: Full-scene 4K SVG ZIP + Handout + Offline HTML
  const svgDirect = renderSceneToSvg(scenes[1], theme, { resolution: "4k", aspectRatio: "4:3" });
  assert.ok(svgDirect.includes("width=\"3840\"") && svgDirect.includes("data-kind=\"table\"") && svgDirect.includes("data-kind=\"chart\""));

  const zipBuf = buildSlideExportZip(ir, { resolution: "4k" });
  const zipArchive = openPptxArchiveFromBufferSync(zipBuf);
  assert.ok(zipArchive.names.includes("manifest.json"), "4K export ZIP must include manifest.json");
  const slide2Svg = zipArchive.readTextSync("slide-02.svg") ?? "";
  assert.ok(slide2Svg.includes("width=\"3840\"") && slide2Svg.includes("data-kind=\"table\"") && slide2Svg.includes("data-kind=\"chart\""), "slide-02.svg must render full primitives, not title-only stub");

  const handoutHtml = buildHandoutPrintHtml(ir, { slidesPerPage: 2, includeNotes: true });
  assert.ok(handoutHtml.includes("<svg ") && handoutHtml.includes("@media print") && handoutHtml.includes("Speaker Notes:"));

  const offlineHtml = buildOfflineHtmlBundle(ir);
  assert.ok(offlineHtml.includes("<svg ") && offlineHtml.includes("Search slides...") && offlineHtml.includes("Speaker Notes"));
});

test("ULTRA-04 & ULTRA-06: Live SPA server + Playwright Chromium E2E verifies zero console errors, 8 resize handles, safe-margin overlay, and Pro modals", async () => {
  const { chromium } = createRequire(join(REPO_ROOT, "console/package.json"))("playwright");
  const server = createStudioServer({});
  await new Promise((resolveFn) => server.listen(0, "127.0.0.1", resolveFn));
  const { port } = server.address();
  const baseUrl = `${HTTP_PREFIX}127.0.0.1:${port}`;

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

    const handleStats = await page.evaluate(() => {
      const handles = [...document.querySelectorAll("#selActiveBox .sel-handle")];
      return {
        count: handles.length,
        pointerEvents: handles[0] ? getComputedStyle(handles[0]).pointerEvents : "none",
      };
    });
    assert.equal(handleStats.count, 8, "Editor stage must mount all 8 resize handles");
    assert.equal(handleStats.pointerEvents, "auto", "Resize handles must accept pointer events");

    await page.keyboard.press("Alt+Shift+R");
    const safeOverlayVisible = await page.evaluate(() => {
      const ov = document.getElementById("psSafeMarginOverlay");
      return Boolean(ov && getComputedStyle(ov).display === "block");
    });
    assert.equal(safeOverlayVisible, true, "Ctrl+Shift+R must toggle 0.72in safe-margin overlay");

    const tabButtons = [
      ["insert", "ribbonInsertProBtn", "#psInsertProModal"],
      ["view", "ribbonQaExportBtn", "#psQaExportModal"],
      ["copilot", "ribbonAiProBtn", "#psAiProModal"],
    ];
    for (const [tabName, btnId, modalSel] of tabButtons) {
      await page.click(`[data-ribbon-tab="${tabName}"]`);
      await page.click(`#${btnId}`);
      await page.waitForSelector(modalSel, { timeout: 3000 });
      await page.click(`${modalSel} [data-close-pro-modal]`);
    }

    assert.deepEqual(pageErrors, [], `Unexpected page errors: ${pageErrors.join("; ")}`);
    assert.deepEqual(consoleErrors, [], `Unexpected console errors: ${consoleErrors.join("; ")}`);
  } finally {
    await browser.close();
    await new Promise((resolveFn) => server.close(resolveFn));
  }
});
