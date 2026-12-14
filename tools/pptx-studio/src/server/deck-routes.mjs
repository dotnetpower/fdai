/** Multi-deck CRUD and .pptx import HTTP route handlers. */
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
import { saveCachedProfile } from "../reference-library.mjs";
import { listThemes } from "../themes.mjs";
import { readJsonBody, readRequestBody, sendJson } from "./http-utils.mjs";

function handleDeckError(res, err) {
  if (err instanceof DeckStoreError) {
    return sendJson(res, err.statusCode, { ok: false, error: err.message, code: err.code });
  }
  return sendJson(res, 500, { ok: false, error: err.message ?? String(err) });
}

export async function handleDeckRoutes(req, res, pathname) {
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
