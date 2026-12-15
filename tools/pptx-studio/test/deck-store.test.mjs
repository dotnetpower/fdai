/** Tests for multi-deck persistence, security guards, .pptx import, REST API, and canvas selection metadata. */
import assert from "node:assert/strict";
import { mkdtemp, readFile, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { compileDeckInMemory } from "../src/cli.mjs";
import {
  DeckStoreError,
  SAMPLE_DECK_ID,
  assertValidDeckId,
  createDeck,
  deleteDeck,
  duplicateDeck,
  getDeck,
  getDecksDir,
  importDeckFromPptxBuffer,
  listDecks,
  renameDeck,
  saveDeck,
} from "../src/deck-store.mjs";
import { inferIrField, renderHtmlPreview } from "../src/html/canvas-renderer.mjs";
import { createStudioServer } from "../src/server.mjs";

const STUDIO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");

async function withIsolatedState(fn) {
  const prev = process.env.PPTX_STUDIO_STATE_DIR;
  const dir = await mkdtemp(join(tmpdir(), "fdai-pptx-decks-"));
  process.env.PPTX_STUDIO_STATE_DIR = dir;
  try {
    return await fn(dir);
  } finally {
    if (prev === undefined) delete process.env.PPTX_STUDIO_STATE_DIR;
    else process.env.PPTX_STUDIO_STATE_DIR = prev;
    await rm(dir, { recursive: true, force: true });
  }
}

test("deck-store enforces ID validation, symlink confinement, sample read-only, and revision locking", async () => {
  await withIsolatedState(async () => {
    // 1. Invalid IDs & path traversal rejected
    for (const bad of ["../escape", "a/b", "a\\b", "", "UPPER", "has space", ".hidden"]) {
      assert.throws(() => assertValidDeckId(bad), DeckStoreError);
    }

    // 2. Built-in sample is listed & read-only
    const initial = await listDecks();
    assert.ok(initial.some((d) => d.id === SAMPLE_DECK_ID && d.isSample === true));
    await assert.rejects(() => saveDeck(SAMPLE_DECK_ID, { title: "Hack" }), /read-only/i);
    await assert.rejects(() => deleteDeck(SAMPLE_DECK_ID), /cannot be deleted/i);

    // 3. Create, get, rename, save with revision check, duplicate, delete
    const created = await createDeck({ title: "Q4 Operations Review", template: "keynote-starter" });
    assert.equal(created.revision, 1);
    assert.equal(created.ir.slides.length, 4);

    const loaded = await getDeck(created.id);
    assert.equal(loaded.ir.meta.title, "Q4 Operations Review");

    const renamed = await renameDeck(created.id, "Q4 Ops Final");
    assert.equal(renamed.revision, 2);
    assert.equal(renamed.ir.meta.title, "Q4 Ops Final");

    // Stale revision must fail with 409 conflict
    await assert.rejects(
      () => saveDeck(created.id, { title: "Stale Write", expectedRevision: 1 }),
      (err) => err instanceof DeckStoreError && err.statusCode === 409 && err.code === "REVISION_CONFLICT",
    );

    const saved = await saveDeck(created.id, {
      title: "Q4 Ops Final v2",
      expectedRevision: 2,
      settings: { pinnedCoverBgThemeId: "custom-bg" },
    });
    assert.equal(saved.revision, 3);
    assert.equal(saved.settings.pinnedCoverBgThemeId, "custom-bg");

    // Duplicate sample deck
    const clonedSample = await duplicateDeck(SAMPLE_DECK_ID, { title: "My FDAI Copy" });
    assert.equal(clonedSample.isSample, false);
    assert.equal(clonedSample.ir.slides.length, 15);

    // Symlink attack inside decks dir is blocked
    const evilTarget = join(tmpdir(), `fdai-evil-${Date.now()}.json`);
    await writeFile(evilTarget, '{"ir":{"slides":[]}}');
    try {
      await symlink(evilTarget, join(getDecksDir(), "symlink-deck.json"));
      await assert.rejects(() => getDeck("symlink-deck"), /symlink/i);
    } finally {
      await rm(evilTarget, { force: true });
    }

    // Delete user decks
    await deleteDeck(created.id);
    await deleteDeck(clonedSample.id);
    await assert.rejects(() => getDeck(created.id), (err) => err.statusCode === 404);
  });
});

test("deck-store safely imports compiled .pptx into editable IR and rejects OLE2 protected containers", async () => {
  await withIsolatedState(async () => {
    const sampleIr = JSON.parse(await readFile(join(STUDIO_ROOT, "samples/fdai-keynote.ir.json"), "utf8"));
    const compiled = await compileDeckInMemory({
      ir: sampleIr,
      irDir: join(STUDIO_ROOT, "samples"),
      factsDoc: null,
      policyDoc: null,
      strictPolicy: false,
      skipRasterize: false,
    });

    const imported = await importDeckFromPptxBuffer(compiled.buffer, { fileName: "Imported Keynote.pptx" });
    assert.equal(imported.deck.isSample, false);
    assert.equal(imported.importReport.slidesImported, 15);
    assert.ok(imported.importReport.warnings.length >= 1);
    assert.equal(imported.deck.ir.slides[0].archetype, "cover");

    // OLE2 protected header rejected cleanly
    const ole2 = Buffer.from([0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    await assert.rejects(
      () => importDeckFromPptxBuffer(ole2, { fileName: "locked.pptx" }),
      (err) => err instanceof DeckStoreError && err.code === "PROTECTED_PPTX",
    );
  });
});

test("HTTP /api/decks CRUD routes and canvas-renderer selection metadata + font XSS sanitization", async () => {
  await withIsolatedState(async () => {
    const server = createStudioServer();
    await new Promise((r) => server.listen(0, "127.0.0.1", r));
    const base = `http://127.0.0.1:${server.address().port}`;
    try {
      const listRes = await fetch(`${base}/api/decks`);
      assert.equal(listRes.status, 200);
      const listJson = await listRes.json();
      assert.ok(listJson.decks.some((d) => d.id === SAMPLE_DECK_ID));

      const createRes = await fetch(`${base}/api/decks`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ title: "API Deck", template: "blank" }),
      });
      assert.equal(createRes.status, 201);
      const { deck } = await createRes.json();
      assert.equal(deck.ir.slides.length, 2);

      const patchRes = await fetch(`${base}/api/decks/${deck.id}`, {
        method: "PATCH",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ title: "API Deck Renamed" }),
      });
      assert.equal(patchRes.status, 200);
      assert.equal((await patchRes.json()).deck.ir.meta.title, "API Deck Renamed");

      const coverRes = await fetch(`${base}/api/decks/${deck.id}/cover-preview`);
      assert.equal(coverRes.status, 200);
      const coverJson = await coverRes.json();
      assert.equal(coverJson.ok, true);
      assert.equal(coverJson.slideCount, 2);
      assert.ok(coverJson.html.includes('data-slide="1"'));
      assert.equal(coverJson.html.includes('data-slide="2"'), false);

      const sampleCoverRes = await fetch(`${base}/api/decks/${SAMPLE_DECK_ID}/cover-preview`);
      assert.equal(sampleCoverRes.status, 200);
      const sampleCoverJson = await sampleCoverRes.json();
      assert.ok(sampleCoverJson.html.includes("FDAI"));

      // Static modular assets served cleanly & path traversal blocked
      const cssRes = await fetch(`${base}/css/stage.css`);
      assert.equal(cssRes.status, 200);
      const jsRes = await fetch(`${base}/js/app.js`);
      assert.equal(jsRes.status, 200);
      const escRes = await fetch(`${base}/..%2fpackage.json`);
      assert.ok(escRes.status === 403 || escRes.status === 404);

      const delRes = await fetch(`${base}/api/decks/${deck.id}`, { method: "DELETE" });
      assert.equal(delRes.status, 200);
    } finally {
      await new Promise((r) => server.close(r));
    }

    // Verify canvas-renderer selection metadata & font injection sanitization
    assert.equal(inferIrField({ name: "Cover Headline", kind: "text" }), "title");
    assert.equal(inferIrField({ name: "Roadmap Lane Title 2", kind: "text" }), "lanes[1].title");
    assert.equal(inferIrField({ name: "Statement Pillar 3", kind: "shape" }), "pillars[2]");

    const html = renderHtmlPreview({
      meta: { title: "XSS Check" },
      theme: {
        fonts: {
          latinDisplay: "Arial';\" onclick=\"alert(1)",
          sansDisplay: "Pretendard<script>",
          latinBody: "Segoe UI",
          sansBody: "Pretendard",
        },
      },
      scenes: [
        {
          id: "s1",
          archetype: "cover",
          background: "FFFFFF",
          primitives: [
            {
              kind: "text",
              name: "Cover Headline",
              x: 1,
              y: 1,
              w: 8,
              h: 1.5,
              text: "Hello",
              fontRole: "display",
              animate: { preset: "fade-glide", delayMs: 80, durMs: 420 },
            },
            {
              kind: "group",
              name: "Animated Group",
              x: 1,
              y: 3,
              w: 4,
              h: 2,
              animate: { preset: "zoom-in", delayMs: 240, durMs: 360 },
              children: [
                { kind: "text", name: "!!morph-pill", x: 1, y: 3, w: 3, h: 0.6, text: "Grouped" },
              ],
            },
            { kind: "shape", name: "Cover Glow Primary", x: 0, y: 0, w: 4, h: 4, fill: "0F62FE" },
          ],
        },
      ],
      mediaRegistry: new Map(),
    });
    assert.ok(html.includes('data-prim-id="s1-p0"'));
    assert.ok(html.includes('data-ir-field="title"'));
    assert.ok(html.includes('data-anim-preset="fade-glide"'));
    assert.ok(html.includes('data-anim-preset="zoom-in"'));
    assert.ok(html.includes('data-morph-key="!!morph-pill"'));
    assert.ok(html.includes('data-selectable="true"'));
    assert.ok(html.includes('data-selectable="false"'));
    assert.ok(!html.includes("onclick="), "Font attribute injection must be sanitized");
    assert.ok(!html.includes("Pretendard<script>"), "Script tag in font name must be stripped");
  });
});
