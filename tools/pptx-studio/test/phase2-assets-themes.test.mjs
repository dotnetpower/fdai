import test from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  EXTENDED_CHART_TYPES,
  computeChartAnnotations,
  parseTabularData,
  renderAdvancedChartSvg,
  serializeTabularData,
} from "../src/assets/chart-advanced.mjs";
import { convertDiagramDslToPrimitives } from "../src/assets/diagram-dsl.mjs";
import { ARCHITECTURE_PRESETS, buildArchitecturePresetPrimitives, searchIcons } from "../src/assets/icon-packs.mjs";
import {
  buildScreenshotAnnotations,
  collectLiveCaptureTargets,
  deleteMediaAsset,
  listMediaAssets,
  saveMediaAsset,
} from "../src/assets/media-library.mjs";
import { buildOmmlXml, buildQrVectorPrimitive, formatLatexToUnicode, renderMathSvg, renderQrSvg } from "../src/assets/qr-and-math.mjs";
import { compilePptx } from "../src/ooxml/compiler.mjs";
import { openPptxArchiveFromBufferSync } from "../src/pptx-reader.mjs";
import { extractEnhancedStyleTokens, resolveMappedSlideLayout } from "../src/style-extractor/enhanced-profile.mjs";
import { applyDensityPreset, applyMasterRulesToScenes, buildCustomBrandTheme, toggleThemeLightDark } from "../src/themes-extended.mjs";
import { THEMES, listThemes } from "../src/themes.mjs";

test("Phase 2 (Area 5): extended charts, spreadsheet CSV/TSV, annotations, icons, architecture presets, diagram DSL, media library, QR & LaTeX/OMML", async () => {
  assert.ok(EXTENDED_CHART_TYPES.includes("waterfall") && EXTENDED_CHART_TYPES.includes("radar") && EXTENDED_CHART_TYPES.includes("treemap") && EXTENDED_CHART_TYPES.includes("gauge"));
  for (const chartType of ["stacked-bar", "stacked-bar-100", "waterfall", "radar", "treemap", "scatter", "bubble", "gauge"]) {
    const svg = renderAdvancedChartSvg({
      chartType,
      title: `Chart ${chartType}`,
      categories: ["A", "B", "C", "D"],
      series: [{ name: "S1", values: [20, 45, 30, 60] }],
      targetValue: 40,
      showAverage: true,
    });
    assert.ok(svg.startsWith("<svg") && svg.includes("</svg>"), `SVG failed for ${chartType}`);
  }

  const parsed = parseTabularData("Month,Cost,Savings\nJan,100,20\nFeb,90,35");
  assert.deepEqual(parsed.categories, ["Jan", "Feb"]);
  assert.equal(parsed.series[1].values[1], 35);
  assert.ok(serializeTabularData(parsed.categories, parsed.series, ",").includes("Feb,90,35"));

  const ann = computeChartAnnotations(parsed.series, { targetValue: 95, showAverage: true, showPeak: true });
  assert.equal(ann.targetValue, 95);
  assert.equal(ann.peak.value, 100);

  assert.ok(searchIcons("azure").length >= 5);
  assert.ok(searchIcons("shield", "fluent").length >= 1);
  assert.ok(Object.keys(ARCHITECTURE_PRESETS).length >= 6);
  const archPrims = buildArchitecturePresetPrimitives("zero-trust");
  assert.ok(archPrims.some((p) => p.kind === "shape") && archPrims.some((p) => p.kind === "connector"));

  const mmd = convertDiagramDslToPrimitives("flowchart LR\nA[Ingress] --> B[Control Plane]\nB --> C[Audit DB]");
  assert.equal(mmd.format, "mermaid");
  assert.equal(mmd.nodes.length, 3);
  assert.equal(mmd.edges.length, 2);

  const d2 = convertDiagramDslToPrimitives("api -> db: query");
  assert.equal(d2.format, "d2");
  assert.equal(d2.nodes.length, 2);

  const puml = convertDiagramDslToPrimitives("@startuml\n[Client] --> [Gateway] : HTTPS\n@enduml");
  assert.equal(puml.format, "plantuml");
  assert.equal(puml.nodes.length, 2);

  const tmpDir = await mkdtemp(join(tmpdir(), "pptx-media-test-"));
  try {
    const buf = Buffer.from("fake-png-bytes-12345");
    const first = await saveMediaAsset(buf, { name: "shot.png", ext: "png" }, tmpDir);
    const second = await saveMediaAsset(buf, { name: "shot-dup.png", ext: "png" }, tmpDir);
    assert.equal(first.deduplicated, false);
    assert.equal(second.deduplicated, true);
    assert.equal((await listMediaAssets(tmpDir)).length, 1);
    assert.equal(await deleteMediaAsset(first.id, tmpDir), true);
  } finally {
    await rm(tmpDir, { recursive: true, force: true });
  }

  const anns = buildScreenshotAnnotations([
    { type: "callout", x: 1, y: 1 },
    { type: "highlight-box", x: 2, y: 2, w: 2, h: 1 },
    { type: "blur", x: 3, y: 3, w: 1.5, h: 0.4 },
    { type: "magnifier", x: 5, y: 2, w: 1.5, h: 1.5 },
  ]);
  assert.equal(anns.length, 4);

  const targets = collectLiveCaptureTargets({ slides: [{ id: "s1", captureUrl: "http://127.0.0.1:5290/overview" }] });
  assert.equal(targets.length, 1);

  assert.ok(renderQrSvg("https://example.com").includes("<svg"));
  const qrPrim = buildQrVectorPrimitive("https://example.com", 1, 1, 1.5);
  assert.equal(qrPrim.kind, "vectorPath");
  assert.equal(formatLatexToUnicode("\\frac{\\alpha + \\beta}{2}"), "(α + β)/(2)");
  assert.ok(renderMathSvg("\\sum_{i=1}^n x_i").includes("<svg"));
  assert.ok(buildOmmlXml("\\frac{1}{2}").includes("<m:f>"));
});

test("Phase 2 (Area 7): 12 built-in themes, Brand Kit builder, Light/Dark toggle, Master rules, Density preset, Enhanced PPTX profile & Mode B mapper", () => {
  const allThemes = listThemes();
  assert.ok(allThemes.length >= 12, `Expected >=12 themes, got ${allThemes.length}`);

  const custom = buildCustomBrandTheme(THEMES["consulting-white"], { id: "brand-custom", name: "Brand Custom", accent1: "#FF5500", cardRadius: 12000 });
  assert.equal(custom.palette.accent1, "FF5500");
  assert.equal(custom.layout.cardRadius, 12000);

  const darkTheme = toggleThemeLightDark(custom, "dark");
  assert.equal(darkTheme.layout.coverDark, true);

  const baseScenes = [
    { background: custom.surfaces.lightCanvas, primitives: [{ kind: "text", x: 1, y: 1, w: 5, h: 1, runs: [{ text: "Cover", sizePt: 30 }] }] },
    { background: custom.surfaces.lightCanvas, primitives: [{ kind: "text", x: 1, y: 1, w: 5, h: 1, runs: [{ text: "Body", sizePt: 16 }] }] },
  ];
  const mastered = applyMasterRulesToScenes(baseScenes, { headerText: "Confidential", watermarkText: "INTERNAL", pageNumberStyle: "page-of" }, custom);
  assert.ok(mastered[1].primitives.some((p) => String(p.name ?? "").includes("Master Watermark")));
  assert.ok(mastered[1].primitives.some((p) => String(p.name ?? "").includes("Master PageNum")));

  const dense = applyDensityPreset(mastered[1], "report");
  assert.equal(dense.densityPreset, "report");
  assert.ok(dense.primitives[0].runs[0].sizePt < 16);

  const { buffer } = compilePptx({ meta: { title: "Style Probe" }, theme: custom, scenes: mastered, mediaRegistry: new Map() });
  const archive = openPptxArchiveFromBufferSync(buffer);
  const tokens = extractEnhancedStyleTokens(archive);
  assert.ok(tokens.chartColorSequence.length >= 6);
  assert.ok(tokens.layouts.length >= 1);
  assert.equal(resolveMappedSlideLayout({ cover: "ppt/slideLayouts/slideLayout2.xml" }, "cover"), "ppt/slideLayouts/slideLayout2.xml");
});
