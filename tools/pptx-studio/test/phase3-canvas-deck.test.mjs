import test from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  HistoryTimeline,
  SAFE_MARGIN_IN,
  alignElements,
  applyDragDelta,
  applyFormatStyle,
  applyResizeHandle,
  cloneElementsForPaste,
  computeDynamicConnectorPoints,
  computeSmartGuides,
  distributeElements,
  extractFormatStyle,
  groupElements,
  nudgeElement,
  reorderLayer,
  resetElementLayoutOverride,
  selectByMarquee,
  snapRotation,
  ungroupElement,
  updateLayerMeta,
} from "../src/editor/canvas-geometry.mjs";
import {
  buildSectionsFromSlides,
  createDeckSnapshot,
  deleteSlideSnippet,
  diffDeckSnapshots,
  filterAndSortDecks,
  findInDeck,
  listSlideSnippets,
  mergeDecks,
  replaceInDeck,
  saveSlideSnippet,
  switchSlideArchetype,
  toggleSlideHidden,
} from "../src/deck/deck-operations.mjs";

test("Phase 3 (Area 3): canvas drag, 8-handle resize, 15deg snap rotation, smart guides, marquee, align/distribute, group/ungroup, layers, clipboard, format painter, anchor connectors, 50-step history", () => {
  const elA = { id: "a", x: 1.0, y: 2.0, w: 2.0, h: 1.0, fill: "2563EB", bold: true };
  const elB = { id: "b", x: 4.0, y: 2.0, w: 2.0, h: 1.0, fill: "FFFFFF" };
  const elC = { id: "c", x: 9.0, y: 2.0, w: 2.0, h: 1.0, fill: "FFFFFF" };

  assert.equal(applyDragDelta(elA, 0.5, -0.25).x, 1.5);
  assert.ok(nudgeElement(elA, "right", true).x > nudgeElement(elA, "right", false).x);

  const resized = applyResizeHandle(elA, "se", 1.0, 0.1, true);
  assert.equal(resized.w, 3);
  assert.equal(resized.h, 1.5);
  assert.equal(snapRotation(23, true), 30);

  const snapped = computeSmartGuides({ x: SAFE_MARGIN_IN + 0.03, y: 2.0, w: 2, h: 1 }, [elB]);
  assert.equal(snapped.x, SAFE_MARGIN_IN);
  assert.ok(snapped.guides.length >= 1);

  assert.equal(selectByMarquee([elA, elB, elC], { x: 0.5, y: 1.5, w: 4.0, h: 2.0 }).length, 2);
  const aligned = alignElements([elA, { ...elB, y: 3.5 }], "top");
  assert.equal(aligned[1].y, 2.0);
  const dist = distributeElements([elA, elB, elC], "horizontal");
  assert.equal(dist[1].x, 5);

  const grouped = groupElements([elA, elB, elC], ["a", "b"], "grp-1");
  assert.equal(grouped.length, 2);
  assert.equal(ungroupElement(grouped, "grp-1").length, 3);

  const reordered = reorderLayer([elA, elB, elC], "a", "front");
  assert.equal(reordered[2].id, "a");
  assert.equal(updateLayerMeta([elA], "a", { locked: true })[0].locked, true);

  const pasted = cloneElementsForPaste([elA], 0.25);
  assert.equal(pasted[0].x, 1.25);
  const styled = applyFormatStyle(elB, extractFormatStyle(elA));
  assert.equal(styled.fill, "2563EB");

  const pts = computeDynamicConnectorPoints(elA, "right", elB, "left");
  assert.deepEqual(pts, [[3, 2.5], [4, 2.5]]);

  const cleared = resetElementLayoutOverride({ layoutOverrides: { a: { x: 5 } } }, "a");
  assert.equal(cleared.layoutOverrides.a, undefined);

  const hist = new HistoryTimeline(50);
  hist.push({ v: 1 }, "Init");
  hist.push({ v: 2 }, "Move");
  hist.push({ v: 3 }, "Style");
  assert.equal(hist.undo().v, 2);
  assert.equal(hist.redo().v, 3);
  assert.equal(hist.jumpTo(0).v, 1);
  assert.equal(hist.list().length, 3);
});

test("Phase 3 (Area 4): sections, hide slide, live archetype switch, find/replace, home filter/sort, slide snippets, merge decks, snapshot diff", async () => {
  const ir = {
    meta: { title: "Deck A" },
    slides: [
      { id: "s1", section: "Intro", archetype: "cover", title: "Hello Cloud" },
      { id: "s2", section: "Details", archetype: "bento-kpi", title: "Cloud KPI", subtitle: "Fast recovery", cards: [{ title: "Q1", body: "A1" }] },
    ],
  };

  const secs = buildSectionsFromSlides(ir);
  assert.equal(secs.length, 2);
  assert.deepEqual(secs[1].slideNumbers, [2]);

  const hiddenIr = toggleSlideHidden(ir, 1);
  assert.equal(hiddenIr.slides[1].hidden, true);

  const switched = switchSlideArchetype(ir.slides[1], "faq-grid");
  assert.equal(switched.archetype, "faq-grid");
  assert.equal(switched.faqs.length, 1);

  assert.equal(findInDeck(ir, "Cloud").length, 2);
  const { ir: repIr, replacedCount } = replaceInDeck(ir, "Cloud", "Azure");
  assert.equal(replacedCount, 2);
  assert.equal(repIr.slides[0].title, "Hello Azure");
  assert.equal(replaceInDeck(ir, "Clo(ud)", "$1", { regex: true }).ir.slides[0].title, "Hello $1");
  assert.equal(findInDeck(ir, "cloud", { caseSensitive: true }).length, 0);

  const slow = { slides: [{ id: "s1", archetype: "cover", title: `${"a".repeat(60)}!` }] };
  assert.throws(() => findInDeck(slow, "(a+)+$", { regex: true }), /takes too long/);
  assert.throws(() => replaceInDeck(slow, "(a+)+$", "x", { regex: true }), /takes too long/);
  assert.throws(() => findInDeck(ir, "(", { regex: true }), /not valid/);

  const sorted = filterAndSortDecks([
    { title: "B Deck", folder: "Sales", tags: ["q1"], pinned: false, updatedAt: "2026-01-01" },
    { title: "A Deck", folder: "Sales", tags: ["q1"], pinned: true, updatedAt: "2025-12-01" },
  ], { folder: "Sales", tag: "q1" });
  assert.equal(sorted[0].title, "A Deck");

  const tmpDir = await mkdtemp(join(tmpdir(), "pptx-snip-test-"));
  try {
    const saved = await saveSlideSnippet("KPI Snippet", ir.slides[1], ["kpi"], tmpDir);
    assert.equal((await listSlideSnippets(tmpDir)).length, 1);
    assert.equal(await deleteSlideSnippet(saved.id, tmpDir), true);
  } finally {
    await rm(tmpDir, { recursive: true, force: true });
  }

  const merged = mergeDecks(ir, { slides: [{ id: "x1", archetype: "closing", title: "End" }] }, [0], true);
  assert.equal(merged.slides.length, 3);

  const snap1 = createDeckSnapshot(ir, "v1");
  const snap2 = createDeckSnapshot(merged, "v2");
  const diff = diffDeckSnapshots(snap1, snap2);
  assert.equal(diff.changedCount, 1);
  assert.equal(diff.changes[0].status, "added");
});
