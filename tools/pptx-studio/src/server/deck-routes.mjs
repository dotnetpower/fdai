/** Multi-deck CRUD, cover preview, and .pptx import HTTP route handlers. */
import { compileDeckInMemory } from "../cli.mjs";
import {
  DeckStoreError,
  createDeck,
  deleteDeck,
  duplicateDeck,
  getDeck,
  importDeckFromPptxBuffer,
  listDecks,
  renameDeck,
  saveDeck,
} from "../deck-store.mjs";
import {
  loadCachedProfiles,
  loadUserSettings,
  saveCachedProfile,
} from "../reference-library.mjs";
import { listThemes, registerCustomTheme, resolveTheme } from "../themes.mjs";
import { readJsonBody, readRequestBody, sendJson } from "./http-utils.mjs";

const coverPreviewCache = new Map();
const MAX_COVER_CACHE = 48;

function putCoverCache(key, value) {
  if (coverPreviewCache.size >= MAX_COVER_CACHE) {
    const firstKey = coverPreviewCache.keys().next().value;
    if (firstKey !== undefined) coverPreviewCache.delete(firstKey);
  }
  coverPreviewCache.set(key, value);
}

async function buildDeckCoverPreview(deck, samplesRoot) {
  const slides = deck.ir?.slides ?? [];
  if (slides.length === 0) {
    return { html: "", slideCount: 0, themeId: deck.ir?.theme ?? "copilot-luminous" };
  }
  const [cachedProfiles, userSettings] = await Promise.all([loadCachedProfiles(), loadUserSettings()]);
  for (const prof of cachedProfiles) {
    registerCustomTheme(prof);
  }
  const profileById = new Map(cachedProfiles.map((p) => [p.id, p]));
  const rawThemeId = deck.ir?.theme ?? userSettings?.activeThemeId ?? "copilot-luminous";
  const pinnedBgId =
    deck.settings?.pinnedCoverBgThemeId !== undefined
      ? deck.settings.pinnedCoverBgThemeId
      : (userSettings?.pinnedCoverBgThemeId ?? null);

  let themeSpec = profileById.get(rawThemeId) ?? rawThemeId;
  try {
    resolveTheme(themeSpec);
  } catch {
    themeSpec = "copilot-luminous";
  }

  const cacheKey = `${deck.id}|${deck.updatedAt ?? ""}|${typeof themeSpec === "string" ? themeSpec : themeSpec.id}|${pinnedBgId ?? ""}`;
  if (coverPreviewCache.has(cacheKey)) {
    return coverPreviewCache.get(cacheKey);
  }

  const firstSlide = structuredClone(slides[0]);
  if (pinnedBgId && firstSlide.archetype === "cover") {
    const pinnedProf = profileById.get(pinnedBgId);
    const bgImg = pinnedProf?.surfaces?.coverBackgroundImage;
    if (bgImg?.dataUrl && !firstSlide.backgroundImage?.dataUrl) {
      firstSlide.backgroundImage = {
        dataUrl: bgImg.dataUrl,
        ext: bgImg.ext || "jpeg",
        coverDark: Boolean(pinnedProf?.layout?.coverDark),
      };
    }
  }

  const singleIr = {
    ...deck.ir,
    slides: [firstSlide],
  };

  const compiled = await compileDeckInMemory({
    ir: singleIr,
    irDir: samplesRoot,
    confineAssets: true,
    factsDoc: null,
    policyDoc: null,
    themeOverride: themeSpec,
    strictPolicy: false,
    skipRasterize: true,
  });

  const payload = {
    html: compiled.htmlContent,
    slideCount: slides.length,
    themeId: compiled.theme.id,
  };
  putCoverCache(cacheKey, payload);
  return payload;
}

function handleDeckError(res, err) {
  if (err instanceof DeckStoreError) {
    return sendJson(res, err.statusCode, { ok: false, error: err.message, code: err.code });
  }
  return sendJson(res, 500, { ok: false, error: err.message ?? String(err) });
}

export async function handleDeckRoutes(req, res, pathname, ctx = {}) {
  if (req.method === "GET" && pathname === "/api/decks") {
    try {
      const decks = await listDecks();
      sendJson(res, 200, { ok: true, decks });
    } catch (err) {
      handleDeckError(res, err);
    }
    return true;
  }

  if (req.method === "POST" && pathname === "/api/decks") {
    try {
      const body = await readJsonBody(req, 8 * 1024 * 1024);
      const deck = await createDeck({
        title: body.title,
        theme: body.theme,
        template: body.template,
        sourceDeckId: body.sourceDeckId ?? null,
        ir: body.ir ?? null,
        facts: body.facts ?? null,
        settings: body.settings ?? {},
      });
      sendJson(res, 201, { ok: true, deck });
    } catch (err) {
      handleDeckError(res, err);
    }
    return true;
  }

  if (req.method === "POST" && pathname === "/api/decks/import-pptx") {
    try {
      const buf = await readRequestBody(req, 32 * 1024 * 1024);
      const rawName = req.headers["x-deck-name"]
        ? decodeURIComponent(String(req.headers["x-deck-name"]))
        : "Imported Deck.pptx";
      const result = await importDeckFromPptxBuffer(buf, { fileName: rawName });
      if (result.stylePack) {
        await saveCachedProfile(result.stylePack).catch(() => {});
      }
      sendJson(res, 201, {
        ok: true,
        deck: result.deck,
        stylePack: result.stylePack,
        importReport: result.importReport,
        themes: listThemes(),
      });
    } catch (err) {
      handleDeckError(res, err);
    }
    return true;
  }

  const coverMatch = pathname.match(/^\/api\/decks\/([^/]+)\/cover-preview$/);
  if (req.method === "GET" && coverMatch) {
    try {
      const id = decodeURIComponent(coverMatch[1]);
      const deck = await getDeck(id);
      const preview = await buildDeckCoverPreview(deck, ctx.samplesRoot);
      sendJson(res, 200, { ok: true, id, ...preview });
    } catch (err) {
      handleDeckError(res, err);
    }
    return true;
  }

  const dupMatch = pathname.match(/^\/api\/decks\/([^/]+)\/duplicate$/);
  if (req.method === "POST" && dupMatch) {
    try {
      const id = decodeURIComponent(dupMatch[1]);
      const body = await readJsonBody(req, 1024 * 1024);
      const deck = await duplicateDeck(id, { title: body.title });
      sendJson(res, 201, { ok: true, deck });
    } catch (err) {
      handleDeckError(res, err);
    }
    return true;
  }

  const itemMatch = pathname.match(/^\/api\/decks\/([^/]+)$/);
  if (!itemMatch) return false;

  const id = decodeURIComponent(itemMatch[1]);

  if (req.method === "GET") {
    try {
      const deck = await getDeck(id);
      sendJson(res, 200, { ok: true, deck });
    } catch (err) {
      handleDeckError(res, err);
    }
    return true;
  }

  if (req.method === "PUT") {
    try {
      const body = await readJsonBody(req, 8 * 1024 * 1024);
      const deck = await saveDeck(id, {
        ir: body.ir,
        facts: body.facts,
        title: body.title,
        settings: body.settings,
        expectedRevision: body.expectedRevision,
      });
      sendJson(res, 200, { ok: true, deck });
    } catch (err) {
      handleDeckError(res, err);
    }
    return true;
  }

  if (req.method === "PATCH") {
    try {
      const body = await readJsonBody(req, 1024 * 1024);
      const deck = await renameDeck(id, body.title);
      sendJson(res, 200, { ok: true, deck });
    } catch (err) {
      handleDeckError(res, err);
    }
    return true;
  }

  if (req.method === "DELETE") {
    try {
      const result = await deleteDeck(id);
      sendJson(res, 200, result);
    } catch (err) {
      handleDeckError(res, err);
    }
    return true;
  }

  return false;
}
