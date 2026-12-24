/** Slide sections, hide slide, live archetype switcher, deck find/replace, home filters, snippets library, merge decks, version diff, crash recovery (Items 53-62). */
import { mkdir, readFile, readdir, unlink, writeFile } from "node:fs/promises";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import vm from "node:vm";

const DEFAULT_SNIPPETS_DIR = resolve(homedir(), ".fdai", "pptx-studio", "snippets");

/** Item 53: Slide sections CRUD + OOXML p14:sectionLst builder. */
export function buildSectionsFromSlides(ir) {
  const slides = ir?.slides ?? [];
  const sections = [];
  let current = null;
  slides.forEach((s, idx) => {
    const secName = s.section || (idx === 0 ? "Opening" : null);
    if (secName && (!current || current.name !== secName)) {
      current = { id: `{${String(sections.length + 1).padStart(8, "0")}-2222-4000-8000-000000000001}`, name: secName, collapsed: Boolean(s.sectionCollapsed), slideNumbers: [] };
      sections.push(current);
    }
    if (!current) {
      current = { id: "{00000001-2222-4000-8000-000000000001}", name: "Default", collapsed: false, slideNumbers: [] };
      sections.push(current);
    }
    current.slideNumbers.push(idx + 1);
  });
  return sections;
}

/** Item 54: Toggle hidden slide (OOXML show="0"). */
export function toggleSlideHidden(ir, slideIndex) {
  const slides = [...(ir?.slides ?? [])];
  if (slideIndex < 0 || slideIndex >= slides.length) return ir;
  slides[slideIndex] = { ...slides[slideIndex], hidden: !slides[slideIndex].hidden };
  return { ...ir, slides };
}

/** Item 56: Live slide archetype switcher preserving core textual content. */
export function switchSlideArchetype(slide, targetArchetype) {
  if (!slide || !targetArchetype) return slide;
  const next = { ...JSON.parse(JSON.stringify(slide)), archetype: targetArchetype };
  if (targetArchetype === "quote-editorial" && !next.quote && next.title) {
    next.quote = typeof next.title === "string" ? next.title : String(next.subtitle ?? "");
  }
  if (targetArchetype === "executive-summary-3col" && !next.bluf && next.subtitle) {
    next.bluf = String(next.subtitle);
  }
  if (targetArchetype === "agenda-index" && !Array.isArray(next.items) && Array.isArray(next.cards)) {
    next.items = next.cards.map((c) => ({ title: c.title ?? "", detail: c.body ?? "" }));
  }
  if (targetArchetype === "faq-grid" && !Array.isArray(next.faqs) && Array.isArray(next.cards)) {
    next.faqs = next.cards.map((c) => ({ q: c.title ?? "", a: c.body ?? "" }));
  }
  return next;
}

const SEARCH_TIMEOUT_MS = 1000;

/** Item 57: Deck-wide Find & Replace with optional RegExp and case sensitivity. */
function buildSearch(query, opts = {}) {
  const source = opts.regex ? String(query) : String(query).replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return { source, flags: opts.caseSensitive ? "g" : "gi" };
}

const SEARCH_SCRIPT = new vm.Script(
  "JSON.stringify(texts.map((t) => [...t.matchAll(new RegExp(source, flags))].map((m) => [m[0], m.index])))",
);

/** Finds a user-supplied pattern with a time limit, so a slow pattern cannot block the server. */
function searchTexts(query, opts, texts) {
  try {
    return JSON.parse(SEARCH_SCRIPT.runInNewContext({ ...buildSearch(query, opts), texts }, { timeout: SEARCH_TIMEOUT_MS }));
  } catch (err) {
    if (err?.code === "ERR_SCRIPT_EXECUTION_TIMEOUT") {
      throw new Error("The search pattern takes too long. Use a simpler pattern.");
    }
    throw new Error(`The search pattern is not valid: ${err?.message ?? err}`);
  }
}

/** Collects every searchable string of the deck with the place it came from. */
function collectText(slides) {
  const found = [];
  const walk = (parent, key, slideIndex, path) => {
    const val = parent[key];
    if (typeof val === "string") {
      found.push({ parent, key, slideIndex, path, text: val });
    } else if (Array.isArray(val)) {
      val.forEach((_, i) => walk(val, i, slideIndex, `${path}[${i}]`));
    } else if (val && typeof val === "object") {
      for (const k of Object.keys(val)) {
        if (k === "id" || k === "archetype") continue;
        walk(val, k, slideIndex, path ? `${path}.${k}` : k);
      }
    }
  };
  slides.forEach((_, idx) => walk(slides, idx, idx, ""));
  return found;
}

export function findInDeck(ir, query, opts = {}) {
  if (!query) return [];
  const places = collectText(ir?.slides ?? []);
  const matches = searchTexts(query, opts, places.map((p) => p.text));
  return places.flatMap(({ slideIndex, path, text }, i) => matches[i].map(([match, index]) => ({
    slideIndex, path, match, index, preview: text.slice(Math.max(0, index - 20), index + match.length + 20),
  })));
}

export function replaceInDeck(ir, query, replacement, opts = {}) {
  if (!query) return { ir, replacedCount: 0 };
  const clone = JSON.parse(JSON.stringify(ir));
  clone.slides = clone.slides ?? [];
  const places = collectText(clone.slides);
  const matches = searchTexts(query, opts, places.map((p) => p.text));
  let replacedCount = 0;
  places.forEach(({ parent, key, text }, i) => {
    let out = "";
    let from = 0;
    for (const [match, index] of matches[i]) {
      out += text.slice(from, index) + String(replacement);
      from = index + match.length;
    }
    parent[key] = out + text.slice(from);
    replacedCount += matches[i].length;
  });
  return { ir: clone, replacedCount };
}

/** Item 58: Home screen folders, tags, search, sort & favorite pins. */
export function filterAndSortDecks(decks = [], opts = {}) {
  const q = String(opts.query ?? "").trim().toLowerCase();
  const folder = opts.folder && opts.folder !== "all" ? String(opts.folder) : null;
  const tag = opts.tag && opts.tag !== "all" ? String(opts.tag).toLowerCase() : null;
  const sortBy = opts.sortBy ?? "updatedAt";

  return decks
    .filter((d) => {
      if (folder && (d.folder ?? "Default") !== folder) return false;
      if (tag && !(d.tags ?? []).some((t) => String(t).toLowerCase() === tag)) return false;
      if (q && !String(d.title ?? "").toLowerCase().includes(q) && !(d.tags ?? []).some((t) => String(t).toLowerCase().includes(q))) {
        return false;
      }
      return true;
    })
    .sort((a, b) => {
      if (Boolean(a.pinned) !== Boolean(b.pinned)) return a.pinned ? -1 : 1;
      if (sortBy === "title") return String(a.title ?? "").localeCompare(String(b.title ?? ""));
      return String(b[sortBy] ?? "").localeCompare(String(a[sortBy] ?? ""));
    });
}

/** Item 59: Reusable Slide Snippets library. */
export async function saveSlideSnippet(name, slide, tags = [], dir = DEFAULT_SNIPPETS_DIR) {
  await mkdir(dir, { recursive: true });
  const id = `snip-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`;
  const record = { id, name: String(name || "Untitled Snippet"), tags, slide: JSON.parse(JSON.stringify(slide)), createdAt: new Date().toISOString() };
  await writeFile(join(dir, `${id}.json`), JSON.stringify(record, null, 2));
  return record;
}

export async function listSlideSnippets(dir = DEFAULT_SNIPPETS_DIR) {
  try {
    const files = await readdir(dir);
    const items = [];
    for (const f of files) {
      if (!f.endsWith(".json")) continue;
      try { items.push(JSON.parse(await readFile(join(dir, f), "utf8"))); } catch { /* ignore */ }
    }
    return items.sort((a, b) => String(b.createdAt ?? "").localeCompare(String(a.createdAt ?? "")));
  } catch {
    return [];
  }
}

export async function deleteSlideSnippet(id, dir = DEFAULT_SNIPPETS_DIR) {
  const safe = String(id ?? "").replace(/[^a-zA-Z0-9_-]/g, "");
  if (!safe) return false;
  try { await unlink(join(dir, `${safe}.json`)); return true; } catch { return false; }
}

/** Item 60: Multi-deck selective slide merge with current theme adaptation. */
export function mergeDecks(targetIr, sourceIr, slideIndices = null, adaptTheme = true) {
  const target = JSON.parse(JSON.stringify(targetIr));
  const srcSlides = sourceIr?.slides ?? [];
  const picked = Array.isArray(slideIndices)
    ? slideIndices.filter((i) => i >= 0 && i < srcSlides.length).map((i) => srcSlides[i])
    : srcSlides;
  const cloned = picked.map((s, idx) => {
    const copy = JSON.parse(JSON.stringify(s));
    copy.id = `${copy.id ?? "merged"}-${Date.now()}-${idx}`;
    if (adaptTheme) delete copy.themeOverride;
    return copy;
  });
  target.slides = [...(target.slides ?? []), ...cloned];
  return target;
}

/** Item 61: Version snapshots & per-slide structural diff. */
export function createDeckSnapshot(ir, tag = "v1") {
  return {
    id: `snap-${Date.now()}`,
    tag: String(tag),
    createdAt: new Date().toISOString(),
    slideCount: (ir?.slides ?? []).length,
    ir: JSON.parse(JSON.stringify(ir)),
  };
}

export function diffDeckSnapshots(snapA, snapB) {
  const slidesA = snapA?.ir?.slides ?? [];
  const slidesB = snapB?.ir?.slides ?? [];
  const maxLen = Math.max(slidesA.length, slidesB.length);
  const changes = [];
  for (let i = 0; i < maxLen; i += 1) {
    const a = slidesA[i];
    const b = slidesB[i];
    if (!a && b) changes.push({ slideIndex: i, status: "added", archetype: b.archetype, title: b.title ?? "" });
    else if (a && !b) changes.push({ slideIndex: i, status: "removed", archetype: a.archetype, title: a.title ?? "" });
    else if (JSON.stringify(a) !== JSON.stringify(b)) {
      changes.push({ slideIndex: i, status: "modified", fromArchetype: a.archetype, toArchetype: b.archetype, title: b.title ?? "" });
    }
  }
  return { fromTag: snapA?.tag, toTag: snapB?.tag, changedCount: changes.length, changes };
}
