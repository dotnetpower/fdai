import test from "node:test";
import assert from "node:assert/strict";
import { buildScenesFromIr } from "../src/archetypes/renderers.mjs";
import {
  CommentThreadStore,
  IncrementalSlideCache,
  MediaOptimizationCache,
  RehearsalTracker,
  computeVirtualWindow,
} from "../src/infra/presentation-collab-plugins.mjs";
import {
  buildHandoutPrintHtml,
  buildOfflineHtmlBundle,
  buildSlideExportZip,
  exportIrToMarkdown,
  importMarkdownToIr,
  importPptxToSlideIr,
  resolveLiveDataBindings,
} from "../src/io/exporters-importers.mjs";
import { compilePptx } from "../src/ooxml/compiler.mjs";
import {
  auditAccessibilityAndReadability,
  auditFactsFreshness,
  autoFitScene,
  computeBufferSimilarity,
  detectLayoutDefects,
  lintDeckConsistency,
  measureHtmlPptxParityDrift,
  mergeEditorialPolicy,
  wcagContrastRatio,
} from "../src/qa/quality-gates.mjs";
import { THEMES } from "../src/themes.mjs";

test("Phase 5 (Area 8): layout defect detection + Auto-Fit, WCAG 4.5:1, consistency linter, editorial policy, facts freshness, SSIM & parity drift", () => {
  assert.ok(wcagContrastRatio("0F172A", "FFFFFF") >= 15);
  assert.ok(wcagContrastRatio("CBD5E1", "FFFFFF") < 4.5);

  const badScene = {
    primitives: [
      { kind: "text", name: "Overflow Box", x: 0.1, y: 1.0, w: 2.0, h: 0.5, sizePt: 18, color: "CBD5E1", runs: [{ text: "Very long text that clearly overflows a small 2 inch by 0.5 inch text box at 18pt font size", sizePt: 18, color: "CBD5E1" }] },
      { kind: "text", name: "Overlap Box", x: 0.5, y: 1.1, w: 2.0, h: 0.5, sizePt: 9, runs: [{ text: "Tiny overlapping text", sizePt: 9 }] },
    ],
  };
  const defects = detectLayoutDefects(badScene);
  assert.ok(defects.some((d) => d.code === "SAFE_MARGIN_VIOLATION"));
  assert.ok(defects.some((d) => d.code === "TEXT_OVERFLOW"));
  assert.ok(defects.some((d) => d.code === "ELEMENT_OVERLAP"));

  const fitted = autoFitScene(badScene);
  assert.ok(fitted.primitives[0].sizePt < 18);

  const a11y = auditAccessibilityAndReadability(badScene, "FFFFFF");
  assert.ok(a11y.findings.some((f) => f.code === "FONT_TOO_SMALL"));
  assert.ok(a11y.findings.some((f) => f.code === "WCAG_LOW_CONTRAST"));
  assert.equal(a11y.readingOrder.length, 2);

  assert.equal(lintDeckConsistency([badScene]).ok, true);
  const mergedPol = mergeEditorialPolicy({ prohibitedTerms: ["완전"] }, { prohibitedTerms: ["절대"] });
  assert.equal(mergedPol.prohibitedTerms.length, 2);

  const freshness = auditFactsFreshness({ facts: [{ key: "subs", value: 52, asOf: "2025-01-01", source: "Azure" }] }, 30, Date.parse("2026-01-01"));
  assert.equal(freshness.ok, false);
  assert.equal(freshness.expired.length, 1);

  assert.equal(computeBufferSimilarity(Buffer.from([10, 20, 30]), Buffer.from([10, 21, 30])), 1.0);
  const drift = measureHtmlPptxParityDrift([{ x: 1, y: 2 }], [{ x: 1.02, y: 2.01 }]);
  assert.equal(drift.withinTolerance, true);
});

test("Phase 5 (Area 9): PPTX->IR reverse import, Handout PDF HTML, SVG ZIP, Markdown/Marp bidirectional, Live Data Binding, Offline HTML bundle", () => {
  const theme = THEMES["copilot-luminous"];
  const ir = {
    meta: { title: "Roundtrip Deck" },
    slides: [
      { id: "s1", archetype: "cover", title: "Active Subscriptions: {{facts.subs}}", subtitle: "Real-time cloud ops", speakerNotes: "Opening note" },
      { id: "s2", archetype: "comparison-table-native", title: "Matrix", speakerNotes: "Compare note" },
    ],
  };

  const bound = resolveLiveDataBindings(ir, { facts: { subs: 52 } });
  assert.equal(bound.resolvedCount, 1);
  assert.equal(bound.ir.slides[0].title, "Active Subscriptions: 52");

  const scenes = buildScenesFromIr(bound.ir, theme);
  const { buffer } = compilePptx({ meta: bound.ir.meta, theme, scenes, mediaRegistry: new Map() });
  const imported = importPptxToSlideIr(buffer, "Re-imported");
  assert.equal(imported.slides.length, 2);
  assert.equal(imported.slides[1].archetype, "comparison-table-native");

  assert.ok(buildHandoutPrintHtml(bound.ir, { slidesPerPage: 4 }).includes("ho-grid"));
  const zipBuf = buildSlideExportZip(bound.ir, { resolution: "4k" });
  assert.ok(Buffer.isBuffer(zipBuf) && zipBuf.length > 200);

  const md = exportIrToMarkdown(bound.ir, "marp");
  assert.ok(md.includes("marp: true"));
  const fromMd = importMarkdownToIr(md);
  assert.equal(fromMd.slides.length, 2);

  const offline = buildOfflineHtmlBundle(bound.ir);
  assert.ok(offline.includes("Search slides...") && offline.includes("Speaker Notes"));
});

test("Phase 5 (Area 10): RehearsalTracker, CommentThreadStore, VirtualWindow, IncrementalSlideCache, MediaOptimizationCache", () => {
  const tracker = new RehearsalTracker();
  tracker.enterSlide(0, 1000);
  tracker.enterSlide(1, 3500);
  const report = tracker.finish(6000);
  assert.equal(report.totalSec, 5);
  assert.equal(report.perSlide.length, 2);

  const comments = new CommentThreadStore();
  const pin = comments.addPin({ slideIndex: 1, x: 0.4, y: 0.3, author: "Lead", text: "Tighten KPI label" });
  comments.reply(pin.id, "Author", "Updated");
  assert.equal(comments.listBySlide(1).length, 1);
  comments.resolve(pin.id, true);
  assert.equal(comments.listBySlide(1).length, 0);

  const win = computeVirtualWindow(100, 1200, 120, 600, 2);
  assert.equal(win.startIndex, 8);
  assert.ok(win.endIndex > win.startIndex);

  const cache = new IncrementalSlideCache();
  let renders = 0;
  const r1 = cache.renderSlide("s1", { title: "A" }, () => { renders += 1; return "<div/>"; });
  const r2 = cache.renderSlide("s1", { title: "A" }, () => { renders += 1; return "<div/>"; });
  assert.equal(r1.cacheHit, false);
  assert.equal(r2.cacheHit, true);
  assert.equal(renders, 1);

  const mcache = new MediaOptimizationCache(10);
  mcache.put("a", Buffer.alloc(6));
  mcache.put("b", Buffer.alloc(6));
  assert.equal(mcache.get("a"), null);
  assert.ok(mcache.get("b") !== null);
});
