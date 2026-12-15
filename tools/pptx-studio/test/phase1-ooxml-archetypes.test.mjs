import test from "node:test";
import assert from "node:assert/strict";
import { buildScenesFromIr, listArchetypeNames } from "../src/archetypes/renderers.mjs";
import { renderHtmlPreview } from "../src/html/canvas-renderer.mjs";
import { compilePptx } from "../src/ooxml/compiler.mjs";
import { ASPECT_RATIO_PRESETS, resolveSlideDimensions } from "../src/ooxml/aspect-ratios.mjs";
import { computeCoverCrop, routeOrthogonalConnector } from "../src/ooxml/primitives.mjs";
import { parseSvgPathD, svgPathToCustGeomXml } from "../src/ooxml/svg-path-to-custgeom.mjs";
import { THEMES } from "../src/themes.mjs";
import { openPptxArchiveFromBufferSync } from "../src/pptx-reader.mjs";

const NEW_22_ARCHETYPES = [
  "agenda-index",
  "executive-summary-3col",
  "comparison-table-native",
  "quadrant-matrix",
  "process-chevron-flow",
  "milestone-timeline",
  "case-study-spotlight",
  "quote-editorial",
  "hero-metric-focus",
  "funnel-conversion",
  "layered-pyramid",
  "venn-intersection",
  "grid-4-quadrant-cards",
  "team-profiles",
  "pricing-tiers",
  "gantt-schedule",
  "analytics-dashboard",
  "code-walkthrough",
  "device-mockup-gallery",
  "full-bleed-photo-overlay",
  "faq-grid",
  "freeform-blank",
];

test("Phase 1: all 22 new slide archetypes compile to OOXML PPTX and HTML canvas", () => {
  const names = listArchetypeNames();
  for (const arch of NEW_22_ARCHETYPES) {
    assert.ok(names.includes(arch), `Missing archetype: ${arch}`);
  }
  const theme = THEMES["copilot-luminous"];
  const ir = {
    meta: {
      title: "Phase 1 Full Archetype Suite",
      aspectRatio: "16:9",
      sections: [
        { name: "Executive", slideNumbers: [1, 2, 3, 4, 5, 6] },
        { name: "Storytelling", slideNumbers: [7, 8, 9, 10, 11, 12] },
      ],
    },
    slides: NEW_22_ARCHETYPES.map((arch, i) => ({
      id: `s-${i + 1}`,
      archetype: arch,
      title: `Archetype ${arch}`,
      eyebrow: `SECTION ${i + 1}`,
      hidden: i === 21,
      notesMeta: { speakingTimeSec: 45, paragraphs: [{ text: `Speaker note for ${arch}`, bold: true }] },
    })),
  };

  const scenes = buildScenesFromIr(ir, theme);
  assert.equal(scenes.length, 22);

  const { buffer, stats } = compilePptx({ meta: ir.meta, theme, scenes, mediaRegistry: new Map() });
  assert.ok(Buffer.isBuffer(buffer) && buffer.length > 5000);
  assert.equal(stats.slides, 22);
  assert.ok(stats.totalTables >= 1, "Expected native OOXML table");
  assert.ok(stats.totalCharts >= 3, "Expected native OOXML charts");
  assert.equal(stats.hiddenSlides, 1);

  const zipMap = openPptxArchiveFromBufferSync(buffer);
  assert.ok(zipMap.has("ppt/charts/chart1.xml"), "Missing native chart part");
  assert.ok(zipMap.has("ppt/embeddings/Microsoft_Excel_Worksheet1.xlsx"), "Missing embedded xlsx");
  assert.ok(zipMap.readTextSync("ppt/presentation.xml").includes("p14:sectionLst"), "Missing OOXML section list");
  assert.ok(zipMap.readTextSync("ppt/slides/slide22.xml").includes('show="0"'), "Missing hidden slide show=0");
  assert.ok(zipMap.readTextSync("ppt/slides/slide3.xml").includes("<a:tbl>"), "Missing native table XML");

  const html = renderHtmlPreview({ meta: ir.meta, theme, scenes, mediaRegistry: new Map() });
  assert.ok(html.includes("ps-table"), "Missing HTML table parity");
  assert.ok(html.includes("ps-chart"), "Missing HTML chart parity");
});

test("Phase 1: OOXML primitives (rich text, bullets, hyperlinks, curved/routed connectors, SVG custGeom, aspect ratios, cover crop, extended motion)", () => {
  const theme = THEMES["copilot-luminous"];
  const dims43 = resolveSlideDimensions("4:3");
  assert.equal(dims43.widthIn, 10);
  assert.equal(dims43.heightIn, 7.5);
  assert.ok(Object.keys(ASPECT_RATIO_PRESETS).length >= 6);

  const crop = computeCoverCrop(1600, 900, 4, 4);
  assert.ok(crop.l > 0 && crop.r > 0 && crop.t === 0);

  const pts = routeOrthogonalConnector([1, 2], [8, 5], [{ x: 4.2, y: 1.5, w: 1.0, h: 4.0 }]);
  assert.equal(pts.length, 4);
  assert.notEqual(pts[1][0], 4.5);

  const cmds = parseSvgPathD("M 0 0 L 100 0 L 50 100 Z");
  assert.equal(cmds.length, 4);
  const cg = svgPathToCustGeomXml("M 0 0 L 100 0 L 50 100 Z", { x: 0, y: 0, w: 100, h: 100 }, 2, 2);
  assert.ok(cg.includes("<a:custGeom>") && cg.includes("<a:close/>"));

  const scenes = [{
    background: theme.surfaces.lightCanvas,
    transition: "morph",
    speakerNotes: "Structured speaker note",
    notesMeta: { speakingTimeSec: 60 },
    primitives: [
      {
        kind: "text",
        name: "Rich Text Box",
        x: 0.72, y: 0.8, w: 8, h: 2,
        paragraphs: [
          {
            bullet: "•",
            runs: [
              { text: "Bold ", bold: true, underline: true, highlight: "FEF08A" },
              { text: "Sup", superscript: true },
              { text: " Link", link: { url: "https://example.com" } },
            ],
          },
          {
            numbered: "arabicPeriod",
            runs: [{ text: "Jump slide", link: { slideNumber: 1 }, strike: true }],
          },
        ],
        animate: { preset: "pulse", trigger: "onClick", delayMs: 0, durMs: 400 },
      },
      {
        kind: "connector",
        name: "Curved Link",
        routing: "curved",
        points: [[1, 3], [6, 4.5]],
        color: "2563EB",
        animate: { preset: "fade-out", trigger: "onClick", delayMs: 0, durMs: 300 },
      },
      {
        kind: "vectorPath",
        name: "Custom Triangle",
        x: 8, y: 3, w: 2, h: 2,
        d: "M 50 0 L 100 100 L 0 100 Z",
        viewBox: { x: 0, y: 0, w: 100, h: 100 },
        fill: "2563EB",
        rotationDeg: 15,
      },
    ],
  }];

  const { buffer } = compilePptx({ meta: { title: "Primitives Test", aspectRatio: "A4-landscape" }, theme, scenes, mediaRegistry: new Map() });
  const zipMap = openPptxArchiveFromBufferSync(buffer);
  const xml = zipMap.readTextSync("ppt/slides/slide1.xml") + zipMap.readTextSync("ppt/slides/_rels/slide1.xml.rels");
  assert.ok(xml.includes('u="sng"'), "Missing underline run");
  assert.ok(xml.includes('strike="sngStrike"'), "Missing strike run");
  assert.ok(xml.includes("<a:highlight>"), "Missing highlight run");
  assert.ok(xml.includes("<a:buChar"), "Missing native bullet");
  assert.ok(xml.includes("<a:buAutoNum"), "Missing native auto numbering");
  assert.ok(xml.includes("ppaction://hlinksldjump"), "Missing internal slide jump");
  assert.ok(xml.includes("https://example.com"), "Missing external hyperlink");
  assert.ok(xml.includes("curvedConnector3"), "Missing curved connector");
  assert.ok(xml.includes("presetClass=\"emph\""), "Missing emphasis animation");
  assert.ok(xml.includes("presetClass=\"exit\""), "Missing exit animation");
});
