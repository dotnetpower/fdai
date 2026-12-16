/** Deck snapshot version history & structural slide-by-slide visual diff REST routes. */
import { mkdir, readdir, readFile, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { assertValidDeckId } from "../deck-store.mjs";
import { analyzeDeckDesignIntelligence } from "../qa/design-intelligence.mjs";
import { getUserStateDir } from "../reference-library.mjs";
import { readJsonBody, sendJson } from "./http-utils.mjs";

const VERSION_ID_RE = /^[a-zA-Z0-9][a-zA-Z0-9_-]{1,63}$/;
const LIST_ROUTE_RE = /^\/api\/decks\/([^/]+)\/versions$/;
const DIFF_ROUTE_RE = /^\/api\/decks\/([^/]+)\/versions\/diff$/;
const RESTORE_ROUTE_RE = /^\/api\/decks\/([^/]+)\/versions\/([^/]+)\/restore$/;

function getVersionsDir(deckId) {
  const safeDeckId = assertValidDeckId(deckId);
  return join(getUserStateDir(), "versions", safeDeckId);
}

function assertValidVersionId(versionId) {
  const v = String(versionId ?? "").trim();
  if (!VERSION_ID_RE.test(v)) {
    throw new Error("Invalid version ID format.");
  }
  return v;
}

function slideTitleText(slide, fallback) {
  if (typeof slide?.title === "string") return slide.title;
  if (Array.isArray(slide?.title)) {
    return slide.title.map((r) => (typeof r === "string" ? r : String(r?.text ?? ""))).join("");
  }
  return fallback;
}

export function computeDeckStructuralDiff(baseIr = {}, currentIr = {}) {
  const baseSlides = Array.isArray(baseIr?.slides) ? baseIr.slides : [];
  const curSlides = Array.isArray(currentIr?.slides) ? currentIr.slides : [];
  const maxLen = Math.max(baseSlides.length, curSlides.length);
  const slideDiffs = [];
  let added = 0;
  let removed = 0;
  let modified = 0;
  let unchanged = 0;

  for (let i = 0; i < maxLen; i += 1) {
    const b = baseSlides[i] ?? null;
    const c = curSlides[i] ?? null;
    if (!b && c) {
      added += 1;
      slideDiffs.push({
        slideIndex: i,
        status: "added",
        beforeTitle: null,
        afterTitle: slideTitleText(c, `Slide ${i + 1}`),
        beforeArchetype: null,
        afterArchetype: c.archetype ?? "unknown",
        changedFields: Object.keys(c),
      });
      continue;
    }
    if (b && !c) {
      removed += 1;
      slideDiffs.push({
        slideIndex: i,
        status: "removed",
        beforeTitle: slideTitleText(b, `Slide ${i + 1}`),
        afterTitle: null,
        beforeArchetype: b.archetype ?? "unknown",
        afterArchetype: null,
        changedFields: Object.keys(b),
      });
      continue;
    }
    const keys = new Set([...Object.keys(b), ...Object.keys(c)]);
    const changedFields = [];
    for (const k of keys) {
      if (JSON.stringify(b[k] ?? null) !== JSON.stringify(c[k] ?? null)) {
        changedFields.push(k);
      }
    }
    if (changedFields.length > 0) {
      modified += 1;
      slideDiffs.push({
        slideIndex: i,
        status: "modified",
        beforeTitle: slideTitleText(b, `Slide ${i + 1}`),
        afterTitle: slideTitleText(c, `Slide ${i + 1}`),
        beforeArchetype: b.archetype ?? "unknown",
        afterArchetype: c.archetype ?? "unknown",
        changedFields,
      });
    } else {
      unchanged += 1;
      slideDiffs.push({
        slideIndex: i,
        status: "unchanged",
        beforeTitle: slideTitleText(b, `Slide ${i + 1}`),
        afterTitle: slideTitleText(c, `Slide ${i + 1}`),
        beforeArchetype: b.archetype ?? "unknown",
        afterArchetype: c.archetype ?? "unknown",
        changedFields: [],
      });
    }
  }

  return {
    summary: {
      baseSlides: baseSlides.length,
      currentSlides: curSlides.length,
      added,
      removed,
      modified,
      unchanged,
    },
    slideDiffs,
  };
}

export async function handleVersionRoutes(req, res, pathname) {
  const listM = pathname.match(LIST_ROUTE_RE);
  if (listM && req.method === "GET") {
    try {
      const deckId = decodeURIComponent(listM[1]);
      const dir = getVersionsDir(deckId);
      let files = [];
      try {
        files = (await readdir(dir)).filter((f) => f.endsWith(".json"));
      } catch {
        files = [];
      }
      const versions = [];
      for (const f of files) {
        try {
          const parsed = JSON.parse(await readFile(join(dir, f), "utf8"));
          versions.push({
            id: parsed.id,
            label: parsed.label,
            createdAt: parsed.createdAt,
            slideCount: parsed.slideCount,
            designScore: parsed.designScore,
          });
        } catch {
          // ignore corrupt snapshot file
        }
      }
      versions.sort((a, b) => String(b.createdAt ?? "").localeCompare(String(a.createdAt ?? "")));
      sendJson(res, 200, { ok: true, deckId, versions });
    } catch (err) {
      sendJson(res, 400, { ok: false, error: err.message });
    }
    return true;
  }

  if (listM && req.method === "POST") {
    try {
      const deckId = decodeURIComponent(listM[1]);
      const dir = getVersionsDir(deckId);
      const body = await readJsonBody(req, 12 * 1024 * 1024);
      const ir = body.ir;
      if (!ir || !Array.isArray(ir.slides)) {
        sendJson(res, 400, { ok: false, error: "Valid IR with slides array is required." });
        return true;
      }
      await mkdir(dir, { recursive: true });
      const createdAt = new Date().toISOString();
      const id = `v-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`;
      const label = String(body.label ?? `Snapshot ${createdAt.slice(0, 16).replace("T", " ")}`).trim().slice(0, 120);
      const intel = analyzeDeckDesignIntelligence(ir, { themeId: body.themeId });
      const record = {
        id,
        deckId,
        label,
        createdAt,
        slideCount: ir.slides.length,
        designScore: intel.overallScore,
        ir,
      };
      const filePath = resolve(dir, `${id}.json`);
      await writeFile(filePath, JSON.stringify(record, null, 2), "utf8");
      sendJson(res, 201, {
        ok: true,
        version: {
          id: record.id,
          label: record.label,
          createdAt: record.createdAt,
          slideCount: record.slideCount,
          designScore: record.designScore,
        },
      });
    } catch (err) {
      sendJson(res, 400, { ok: false, error: err.message });
    }
    return true;
  }

  const diffM = pathname.match(DIFF_ROUTE_RE);
  if (diffM && req.method === "POST") {
    try {
      const deckId = decodeURIComponent(diffM[1]);
      const body = await readJsonBody(req, 12 * 1024 * 1024);
      let baseIr = body.baseIr ?? null;
      let versionMeta = null;
      if (!baseIr && body.versionId) {
        const dir = getVersionsDir(deckId);
        const vid = assertValidVersionId(body.versionId);
        const raw = await readFile(resolve(dir, `${vid}.json`), "utf8");
        const parsed = JSON.parse(raw);
        baseIr = parsed.ir;
        versionMeta = {
          id: parsed.id,
          label: parsed.label,
          createdAt: parsed.createdAt,
          designScore: parsed.designScore,
        };
      }
      if (!baseIr) {
        sendJson(res, 400, { ok: false, error: "versionId or baseIr is required." });
        return true;
      }
      const diff = computeDeckStructuralDiff(baseIr, body.currentIr ?? {});
      sendJson(res, 200, { ok: true, version: versionMeta, baseIr, ...diff });
    } catch (err) {
      sendJson(res, 400, { ok: false, error: err.message });
    }
    return true;
  }

  const restoreM = pathname.match(RESTORE_ROUTE_RE);
  if (restoreM && req.method === "POST") {
    try {
      const deckId = decodeURIComponent(restoreM[1]);
      const vid = assertValidVersionId(decodeURIComponent(restoreM[2]));
      const dir = getVersionsDir(deckId);
      const raw = await readFile(resolve(dir, `${vid}.json`), "utf8");
      const parsed = JSON.parse(raw);
      sendJson(res, 200, {
        ok: true,
        version: {
          id: parsed.id,
          label: parsed.label,
          createdAt: parsed.createdAt,
          slideCount: parsed.slideCount,
          designScore: parsed.designScore,
        },
        ir: parsed.ir,
      });
    } catch (err) {
      sendJson(res, 404, { ok: false, error: err.message });
    }
    return true;
  }

  return false;
}
