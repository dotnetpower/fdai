/** REST routes for deck operations: find/replace, archetype switch, merge, snapshot diff, snippets (Phase 3). */
import {
  buildSectionsFromSlides,
  deleteSlideSnippet,
  diffDeckSnapshots,
  findInDeck,
  listSlideSnippets,
  mergeDecks,
  replaceInDeck,
  saveSlideSnippet,
  switchSlideArchetype,
} from "../deck/deck-operations.mjs";
import { readJsonBody, sendJson } from "./http-utils.mjs";

export async function handleDeckOpsRoutes(req, res, pathname) {
  if (req.method === "POST" && pathname === "/api/deck-ops/find") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, hits: findInDeck(body.ir, body.query, body.options) });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/deck-ops/replace") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, ...replaceInDeck(body.ir, body.query, body.replacement ?? "", body.options) });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/deck-ops/switch-archetype") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, slide: switchSlideArchetype(body.slide, body.targetArchetype) });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/deck-ops/sections") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, sections: buildSectionsFromSlides(body.ir) });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/deck-ops/merge") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, ir: mergeDecks(body.targetIr, body.sourceIr, body.slideIndices, body.adaptTheme !== false) });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/deck-ops/diff") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, diff: diffDeckSnapshots(body.snapA, body.snapB) });
    return true;
  }
  if (req.method === "GET" && pathname === "/api/snippets") {
    sendJson(res, 200, { ok: true, items: await listSlideSnippets() });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/snippets") {
    const body = await readJsonBody(req);
    const saved = await saveSlideSnippet(body.name, body.slide, body.tags ?? []);
    sendJson(res, 200, { ok: true, item: saved });
    return true;
  }
  if (req.method === "DELETE" && pathname.startsWith("/api/snippets/")) {
    const id = pathname.slice("/api/snippets/".length);
    sendJson(res, 200, { ok: await deleteSlideSnippet(id) });
    return true;
  }
  return false;
}
