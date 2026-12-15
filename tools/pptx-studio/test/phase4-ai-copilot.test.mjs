import test from "node:test";
import assert from "node:assert/strict";
import {
  AUDIENCE_PERSONAS,
  applyInplaceTextAction,
  generateDeckFromSource,
  generateVisualIrFromPrompt,
  recommendLayoutsForSlide,
  translateDeckWithAutoFit,
} from "../src/ai/deck-authoring.mjs";
import {
  applySelectiveIrDiff,
  computeIrPatchDiff,
  diagnoseSlideVisuals,
  generatePresenterScript,
  generateQaAndAppendixSlides,
  resolveMentionContext,
  reviewDeckStoryline,
} from "../src/ai/deck-review-and-diff.mjs";

test("Phase 4 (Area 6): doc->deck, 3-option layout recommender, inplace actions, NL->visual, personas, multilingual auto-fit", () => {
  assert.ok(Object.keys(AUDIENCE_PERSONAS).length >= 4);

  const md = "# Cloud Reliability\n- 99.95% uptime across 52 subscriptions\n## Architecture\n```yaml\nkind: Policy\n```\n## Comparison\n| A | B | C |";
  const deck = generateDeckFromSource(md, { persona: "cio" });
  assert.ok(deck.slides.length >= 5);
  assert.equal(deck.slides[0].archetype, "cover");
  assert.equal(deck.slides[deck.slides.length - 1].archetype, "closing");
  assert.ok(deck.slides.some((s) => s.archetype === "code-walkthrough"));
  assert.ok(deck.slides.some((s) => s.archetype === "comparison-table-native"));

  const recs = recommendLayoutsForSlide({ kpis: [{ label: "MTTD", value: "14s" }] });
  assert.equal(recs.length, 3);
  assert.equal(recs[0].archetype, "analytics-dashboard");

  assert.ok(applyInplaceTextAction("First sentence. Second sentence.", "concise").endsWith("sentence."));
  assert.ok(applyInplaceTextAction("Latency dropped 45% to 12ms", "metric-focus").includes("45%"));
  assert.equal(applyInplaceTextAction("A; B; C; D", "three-bullets").split("\n").length, 3);
  assert.ok(!applyInplaceTextAction("위협을 원천 차단합니다", "tone-polish").includes("원천 차단"));

  const chartPatch = generateVisualIrFromPrompt("Q1-Q4 비용 추이 line chart 그려줘");
  assert.equal(chartPatch.kind, "chart");
  assert.equal(chartPatch.chartType, "line");

  const translated = translateDeckWithAutoFit(deck, "en");
  assert.equal(translated.targetLang, "en");
  assert.ok(translated.autoFitFontScale < 1.0);
});

test("Phase 4 (Area 6): visual debugger, storyline review, presenter script, Q&A/appendix, IR diff selective accept, @mentions", () => {
  const ir = {
    meta: { title: "FDAI Control Plane" },
    slides: [
      { id: "s1", archetype: "cover", title: "FDAI Control Plane" },
      { id: "s2", archetype: "bento-kpi", title: "A very long headline that intentionally exceeds sixty-eight characters to trigger visual overflow risk detection", cards: Array.from({ length: 7 }, (_, i) => ({ title: `C${i}` })) },
      { id: "s3", archetype: "closing", title: "FDAI Control Plane" },
    ],
  };

  const diag = diagnoseSlideVisuals(ir.slides[1], 1);
  assert.ok(diag.issues.some((i) => i.code === "TITLE_OVERFLOW_RISK"));
  assert.ok(diag.issues.some((i) => i.code === "HIGH_CARD_DENSITY"));

  const review = reviewDeckStoryline(ir);
  assert.ok(review.findings.some((f) => f.type === "duplicate-title"));
  assert.ok(review.score < 100);

  const scripts = generatePresenterScript(ir, { totalMinutes: 10, persona: "security-auditor" });
  assert.equal(scripts.length, 3);
  assert.ok(scripts.every((s) => s.speakingTimeSec >= 15));

  const qaSlides = generateQaAndAppendixSlides(ir, { persona: "cio" });
  assert.equal(qaSlides.length, 2);
  assert.equal(qaSlides[0].archetype, "faq-grid");

  const before = { title: "Old Title", subtitle: "Old Sub", eyebrow: "OLD" };
  const after = { title: "New Title", subtitle: "New Sub", eyebrow: "OLD" };
  const diff = computeIrPatchDiff(before, after);
  assert.equal(diff.length, 2);
  const partial = applySelectiveIrDiff(before, diff, ["title"]);
  assert.equal(partial.title, "New Title");
  assert.equal(partial.subtitle, "Old Sub");

  const resolved = resolveMentionContext("Check @slide-2 against @facts and @selection", {
    ir,
    facts: { subscriptions: 52 },
    selection: { id: "el-1" },
  });
  assert.deepEqual(resolved.mentions, ["@slide-2", "@facts", "@selection"]);
  assert.equal(resolved.context.facts.subscriptions, 52);
});
