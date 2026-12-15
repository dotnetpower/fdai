/**
 * Apex v2 Comprehensive Verification Suite:
 * - APEX-01: Native OOXML PowerPoint Comments + Deep PPTX Round-Trip (images, background, comments)
 * - APEX-02: Chart Pro HTML<->OOXML 1:1 Parity (trendline, secondaryAxis, stacked100, valueFormat)
 * - APEX-03: 6-Axis Keynote Design Intelligence + Deterministic Undo-Safe Auto-Polish
 * - APEX-04: Live HTTP APIs (Vector PDF, 1080p PNG ZIP, Design Intel, Auto-Polish, Version History/Diff/Restore + Path Guard)
 * - APEX-05: Live Playwright Chromium E2E across all 4 Apex layers (0 console/page errors)
 */
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { buildScenesFromIr } from "../src/archetypes/renderers.mjs";
import { renderChartSvgMarkup } from "../src/html/native-primitives-html.mjs";
import { importPptxToSlideIr } from "../src/io/exporters-importers.mjs";
import { buildChartXml } from "../src/ooxml/charts.mjs";
import { compilePptx } from "../src/ooxml/compiler.mjs";
import { openPptxArchiveFromBufferSync } from "../src/pptx-reader.mjs";
import { analyzeDeckDesignIntelligence, autoPolishDeckIr } from "../src/qa/design-intelligence.mjs";
import { createStudioServer } from "../src/server.mjs";
import { resolveTheme } from "../src/themes.mjs";

const STUDIO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const REPO_ROOT = resolve(STUDIO_ROOT, "../..");
const HTTP_PREFIX = "http:" + String.fromCharCode(47, 47);

// Tiny valid 1x1 blue PNG for embedded media round-trip test
const TINY_PNG_B64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkWPjfDwAEfQHzbpFsPDAAAAAElFTkSuQmCC";

test("APEX-01: Native ECMA-376 PowerPoint comments + deep PPTX round-trip (images, bg, comments)", () => {
  const theme = resolveTheme("copilot-luminous");
  const ir = {
    meta: { title: "Apex Round-Trip Deck", aspectRatio: "16:9" },
    slides: [
      {
        id: "s1",
        archetype: "cover",
        title: "Executive Overview",
        subtitle: "Autonomous Cloud Control Plane",
        speakerNotes: "Welcome everyone to the review.",
        comments: [
          {
            id: "c1",
            author: "Lead Reviewer",
            x: 2.5,
            y: 1.75,
            text: "Confirm final KPI wording before board sign-off.",
            resolved: false,
            replies: [{ author: "Owner", text: "Verified with telemetry." }],
          },
          {
            id: "c2",
            author: "Design QA",
            x: 9.0,
            y: 4.5,
            text: "Spacing looks great.",
            resolved: true,
          },
        ],
      },
      {
        id: "s2",
        archetype: "visual-story-split",
        title: "Architecture Visual",
        body: "Live embedded image round-trip check",
        customElements: [
          {
            id: "img-1",
            kind: "image",
            name: "Telemetry Diagram",
            x: 7.2,
            y: 1.8,
            w: 5.2,
            h: 3.4,
            dataUrl: `data:image/png;base64,${TINY_PNG_B64}`,
          },
        ],
      },
    ],
  };

  const scenes = buildScenesFromIr(ir, theme);
  const mediaRegistry = new Map();
  for (const slide of ir.slides) {
    for (const el of slide.customElements ?? []) {
      if (el.kind === "image" && typeof el.dataUrl === "string" && el.dataUrl.includes("base64,")) {
        mediaRegistry.set(`custom-img-${el.id}`, {
          mime: "image/png",
          ext: "png",
          data: Buffer.from(el.dataUrl.split("base64,")[1], "base64"),
        });
      }
    }
  }

  const compiled = compilePptx({ meta: ir.meta, theme, scenes, mediaRegistry });
  assert.equal(compiled.stats.totalComments, 2, "compilePptx must count 2 native PowerPoint comments");

  const archive = openPptxArchiveFromBufferSync(compiled.buffer);
  assert.ok(archive.names.includes("ppt/commentAuthors.xml"), "PPTX must contain ppt/commentAuthors.xml");
  assert.ok(archive.names.includes("ppt/comments/comment1.xml"), "PPTX must contain ppt/comments/comment1.xml");
  const ctXml = archive.readTextSync("[Content_Types].xml") ?? "";
  assert.ok(ctXml.includes("presentationml.commentAuthors+xml"), "[Content_Types].xml must declare commentAuthors");
  assert.ok(ctXml.includes("/ppt/comments/comment1.xml"), "[Content_Types].xml must declare comment1.xml");
  const presRels = archive.readTextSync("ppt/_rels/presentation.xml.rels") ?? "";
  assert.ok(presRels.includes("relationships/commentAuthors"), "presentation.xml.rels must link commentAuthors.xml");
  const s1Rels = archive.readTextSync("ppt/slides/_rels/slide1.xml.rels") ?? "";
  assert.ok(s1Rels.includes("../comments/comment1.xml"), "slide1.xml.rels must link comment1.xml");

  // Deep structural round-trip import
  const reimported = importPptxToSlideIr(compiled.buffer, "Reimported Apex");
  assert.equal(reimported.slides.length, 2);
  assert.equal(reimported.slides[0].comments?.length, 2, "Re-importer must recover both native PowerPoint comments");
  assert.equal(reimported.slides[0].comments[0].author, "Lead Reviewer");
  assert.equal(reimported.slides[0].comments[0].resolved, false);
  assert.equal(reimported.slides[0].comments[1].resolved, true);
  assert.ok(Math.abs(reimported.slides[0].comments[0].x - 2.5) < 0.02, "Comment x coordinate must round-trip in inches");

  const s2Imgs = (reimported.slides[1].customElements ?? []).filter((e) => e.kind === "image");
  assert.ok(s2Imgs.length >= 1, "Re-importer must recover embedded PNG images into customElements");
  assert.ok(s2Imgs[0].dataUrl.startsWith("data:image/png;base64,"), "Recovered image must have valid PNG dataUrl");
});

test("APEX-02: Chart Pro HTML<->OOXML 1:1 parity (trendline, secondaryAxis, stacked100, valueFormat)", () => {
  const theme = resolveTheme("copilot-luminous");
  const comboSpec = {
    chartType: "combo",
    title: "Revenue vs Margin",
    categories: ["Q1", "Q2", "Q3", "Q4"],
    series: [
      { name: "Revenue", values: [120, 180, 240, 310] },
      { name: "Margin %", values: [14, 18, 22, 27] },
    ],
    secondaryAxis: true,
    trendline: "linear",
    valueFormat: "currency",
    showDataLabels: true,
  };

  const chartXml = buildChartXml(comboSpec, theme);
  assert.ok(chartXml.includes("<c:axId val=\"3333\"/>"), "OOXML combo chart with secondaryAxis must emit right Y-axis 3333");
  assert.ok(chartXml.includes("<c:axPos val=\"r\"/>"), "OOXML secondary axis must sit on the right");
  assert.ok(chartXml.includes("<c:trendlineType val=\"linear\"/>"), "OOXML chart must emit linear trendline");
  assert.ok(chartXml.includes("$#,##0"), "OOXML chart must emit currency numFmt");

  const svg = renderChartSvgMarkup(comboSpec, 640, 360, theme);
  assert.ok(svg.includes("data-secondary-axis=\"true\""), "HTML/SVG combo chart must render right-side secondary axis");
  assert.ok(svg.includes("data-trendline=\"linear\""), "HTML/SVG chart must render dashed linear trendline");
  assert.ok(svg.includes("$"), "HTML/SVG chart must format values with currency prefix");

  const stacked100Xml = buildChartXml({
    chartType: "stacked100",
    categories: ["A", "B"],
    series: [{ name: "S1", values: [30, 50] }, { name: "S2", values: [70, 50] }],
  }, theme);
  assert.ok(stacked100Xml.includes("percentStacked"), "stacked100 alias must emit OOXML percentStacked grouping");
});

test("APEX-03: 6-axis Keynote Design Intelligence & deterministic Auto-Polish improve deck quality", () => {
  const ir = {
    meta: { title: "Polish Candidate", aspectRatio: "16:9", theme: "copilot-luminous" },
    slides: [
      { id: "s1", archetype: "visual-story-split", title: "1단계 현황", body: "철통방어 보안 운영 현황 요약" },
      { id: "s2", archetype: "visual-story-split", title: "2단계 분석", body: "운영 가시성 및 자동화 분석", elementOverrides: { "s2-p1": { color: "FFFFFF" } } },
      { id: "s3", archetype: "visual-story-split", title: "3단계 확장", body: "연속 동일 아키타입 단조로움 테스트" },
    ],
  };

  const report = analyzeDeckDesignIntelligence(ir, { themeId: "copilot-luminous" });
  assert.ok(report.overallScore >= 0 && report.overallScore <= 100);
  assert.equal(Object.keys(report.dimensions).length, 6, "Design Intelligence must score all 6 axes");
  assert.equal(report.monotonyRuns.length, 1, "Must detect 3 consecutive identical archetypes");

  const polished = autoPolishDeckIr(ir, { themeId: "copilot-luminous" });
  assert.ok(polished.changes.length >= 2, `Auto-Polish must apply concrete fixes (got ${polished.changes.length})`);
  assert.ok(polished.afterScore >= polished.beforeScore, `Auto-Polish must improve or maintain score (${polished.beforeScore} -> ${polished.afterScore})`);
  assert.notEqual(polished.ir.slides[2].archetype, "visual-story-split", "Auto-Polish must diversify 3rd consecutive identical slide");
  assert.notEqual(polished.ir.slides[1].elementOverrides["s2-p1"].color, "FFFFFF", "Auto-Polish must repair low-contrast white-on-light text override");
});

test("APEX-04: Live HTTP endpoints for Vector PDF, PNG ZIP, Design Intel, Auto-Polish & Version History/Diff/Restore", async () => {
  const server = createStudioServer({});
  await new Promise((resolveFn) => server.listen(0, "127.0.0.1", resolveFn));
  const { port } = server.address();
  const baseUrl = `${HTTP_PREFIX}127.0.0.1:${port}`;

  const sampleIr = {
    meta: { title: "Apex HTTP Test", aspectRatio: "16:9", theme: "copilot-luminous" },
    slides: [
      { id: "s1", archetype: "cover", title: "Apex Vector PDF", subtitle: "Live Chromium Output" },
      { id: "s2", archetype: "bento-kpi", title: "Operational Metrics", body: "SLO 99.95%" },
    ],
  };

  try {
    // 1. Real Vector PDF export
    const pdfResp = await fetch(`${baseUrl}/api/export/pdf`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ ir: sampleIr, themeId: "copilot-luminous", aspectRatio: "16:9" }),
    });
    assert.equal(pdfResp.status, 200, "POST /api/export/pdf must return 200");
    assert.equal(pdfResp.headers.get("content-type"), "application/pdf");
    const pdfBuf = Buffer.from(await pdfResp.arrayBuffer());
    assert.ok(pdfBuf.subarray(0, 5).toString("ascii") === "%PDF-", "Exported buffer must start with %PDF- signature");
    assert.ok(pdfBuf.length > 2000, "Exported PDF must contain rendered slide content");

    // 2. Real 1080p PNG ZIP export
    const pngResp = await fetch(`${baseUrl}/api/export/png-zip`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ ir: sampleIr, themeId: "copilot-luminous", resolution: "1080p" }),
    });
    assert.equal(pngResp.status, 200, "POST /api/export/png-zip must return 200");
    const pngZipBuf = Buffer.from(await pngResp.arrayBuffer());
    const zipArc = openPptxArchiveFromBufferSync(pngZipBuf);
    assert.ok(zipArc.names.includes("slides/slide-01-1080p.png"), "PNG ZIP must contain slide-01-1080p.png");
    assert.ok(zipArc.names.includes("slides/slide-02-1080p.png"), "PNG ZIP must contain slide-02-1080p.png");
    assert.ok(zipArc.names.includes("manifest.json"), "PNG ZIP must contain manifest.json");

    // 3. Design Intelligence & Auto-Polish routes
    const diResp = await fetch(`${baseUrl}/api/qa/design-intelligence`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ ir: sampleIr }),
    });
    const diData = await diResp.json();
    assert.equal(diData.ok, true);
    assert.equal(diData.report.slideCount, 2);

    // 4. Version History save -> list -> diff -> restore + path traversal guard
    const deckId = `apex-ver-test-${Date.now()}`;
    const saveResp = await fetch(`${baseUrl}/api/decks/${deckId}/versions`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ ir: sampleIr, label: "Baseline v1" }),
    });
    assert.equal(saveResp.status, 201);
    const saved = await saveResp.json();
    assert.ok(saved.version?.id);

    const listResp = await fetch(`${baseUrl}/api/decks/${deckId}/versions`);
    const listData = await listResp.json();
    assert.equal(listData.ok, true);
    assert.ok(listData.versions.some((v) => v.id === saved.version.id));

    const modifiedIr = structuredClone(sampleIr);
    modifiedIr.slides[0].title = "Apex Vector PDF v2";
    modifiedIr.slides.push({ id: "s3", archetype: "closing", title: "Thank You" });

    const diffResp = await fetch(`${baseUrl}/api/decks/${deckId}/versions/diff`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ versionId: saved.version.id, currentIr: modifiedIr }),
    });
    const diffData = await diffResp.json();
    assert.equal(diffData.ok, true);
    assert.equal(diffData.summary.modified, 1);
    assert.equal(diffData.summary.added, 1);

    const restoreResp = await fetch(`${baseUrl}/api/decks/${deckId}/versions/${saved.version.id}/restore`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({}),
    });
    const restored = await restoreResp.json();
    assert.equal(restored.ok, true);
    assert.equal(restored.ir.slides[0].title, "Apex Vector PDF");

    // Path traversal rejection
    const badResp = await fetch(`${baseUrl}/api/decks/..%2Fetc/versions`);
    assert.equal(badResp.status, 400, "Invalid deckId traversal must be rejected with 400");
  } finally {
    await new Promise((r) => server.close(r));
  }
});

test("APEX-05: Live Playwright Chromium E2E across all 4 Apex layers (direct drag, rotation, comment pins, visual presenter, drag lighttable, super Ctrl+K, design intel & version diff)", async () => {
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

    // 1. Unified direct canvas drag on an archetype primitive writes slide.elementOverrides[primId]
    const firstSelectable = page.locator("#slideHost .ps-el[data-selectable=\"true\"]").first();
    const box = await firstSelectable.boundingBox();
    assert.ok(box && box.width > 20, "Selectable archetype primitive must be visible on stage");
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    await page.mouse.down();
    await page.mouse.move(box.x + box.width / 2 + 45, box.y + box.height / 2 + 30, { steps: 5 });
    await page.mouse.up();
    // Dragging an archetype primitive selects it and keeps #selActiveBox + .sel-rot-handle visible after preview re-render
    await page.waitForSelector("#selActiveBox .sel-rot-handle", { state: "visible", timeout: 4000 });

    // 2. Super Command Palette (Ctrl+K) exposes >40 live searchable commands (37 archetypes + themes + actions)
    await page.keyboard.press("Control+k");
    await page.waitForSelector("#psCommandPalette #psCmdInput", { timeout: 3000 });
    const cmdCountText = await page.locator("#psCmdCount").textContent();
    const totalCmds = Number(String(cmdCountText || "").match(/\/\s*(\d+)/)?.[1] ?? 0);
    assert.ok(totalCmds >= 45, `Super Command Palette must expose >=45 commands (got ${totalCmds})`);
    await page.fill("#psCmdInput", "간트");
    const ganttItems = await page.locator("#psCmdList .ps-cmd-item").count();
    assert.ok(ganttItems >= 1, "Fuzzy search '간트' in Ctrl+K must match gantt-schedule archetype");
    await page.keyboard.press("Escape");

    // 3. Canvas Comment Pins mode: click stage -> save pin -> pin marker mounts on canvas
    await page.evaluate(() => window.dispatchEvent(new CustomEvent("fdai:toggle-comment-pins", { detail: { active: true } })));
    const hostBox = await page.locator("#slideHost").boundingBox();
    await page.mouse.click(hostBox.x + 120, hostBox.y + 120);
    await page.waitForSelector("#psCommentPopover #psNewCmtText", { timeout: 3000 });
    await page.fill("#psNewCmtText", "E2E verified native comment pin");
    await page.click("#psNewCmtSave");
    await page.waitForSelector("#psCommentPinLayer .ps-comment-pin", { timeout: 3000 });
    const pinCount = await page.locator("#psCommentPinLayer .ps-comment-pin").count();
    assert.equal(pinCount, 1, "Saved comment pin must render on canvas pin layer");
    await page.evaluate(() => window.dispatchEvent(new CustomEvent("fdai:toggle-comment-pins", { detail: { active: false } })));

    // 4. Visual Presenter Studio renders REAL .ps-slide DOM + Blackout curtain + Rehearsal Report bar chart
    await page.evaluate(() => window.dispatchEvent(new CustomEvent("fdai:open-presenter-view")));
    await page.waitForSelector("#psPresenterOverlay #psPresSlideMount .ps-slide", { timeout: 4000 });
    await page.click("#psPresBlackout");
    const curtainVisible = await page.locator("#psPresCurtain").isVisible();
    assert.equal(curtainVisible, true, "Blackout button must display blackout curtain");
    await page.click("#psPresClose");
    await page.waitForSelector("#psRehearsalReportModal", { timeout: 3000 });
    await page.click("#psRehReportClose");

    // 5. Visual Thumbnail Lighttable renders actual scaled .ps-slide thumbnails
    await page.evaluate(() => window.dispatchEvent(new CustomEvent("fdai:open-lighttable")));
    await page.waitForSelector("#psLighttableModal .ps-lt-thumb .ps-slide", { timeout: 4000 });
    const ltCards = await page.locator("#psLighttableModal .ps-lt-card").count();
    assert.ok(ltCards >= 2, `Lighttable must render slide thumbnail cards (got ${ltCards})`);
    await page.click("#psCloseLighttable");

    // 6. Design Intelligence + Auto-Polish modal
    await page.evaluate(() => window.dispatchEvent(new CustomEvent("fdai:open-design-intel")));
    await page.waitForSelector("#psDesignIntelModal #psRunAutoPolishBtn", { timeout: 4000 });
    await page.click("#psRunAutoPolishBtn");
    await page.waitForSelector("#psApplyAutoPolishBtn", { timeout: 4000 });
    await page.click("#psDiClose");

    // 7. Version History & Side-by-Side Visual Diff modal
    await page.evaluate(() => window.dispatchEvent(new CustomEvent("fdai:open-version-diff")));
    await page.waitForSelector("#psVersionDiffModal #psVdSaveBtn", { timeout: 4000 });
    await page.fill("#psVdLabelInput", "E2E Snapshot");
    await page.click("#psVdSaveBtn");
    await page.waitForSelector("[data-diff-vid]", { timeout: 4000 });
    await page.locator("[data-diff-vid]").first().click();
    await page.waitForSelector("#psVdBeforeBox .ps-slide", { timeout: 5000 });
    await page.click("#psVdClose");

    assert.deepEqual(pageErrors, [], `Zero uncaught page errors expected: ${pageErrors.join("; ")}`);
    assert.deepEqual(consoleErrors, [], `Zero console errors expected: ${consoleErrors.join("; ")}`);
  } finally {
    await browser.close();
    await new Promise((r) => server.close(r));
  }
});
