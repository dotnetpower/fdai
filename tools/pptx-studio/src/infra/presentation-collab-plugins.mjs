/** Presentation rehearsal timing, pin comments, virtual scroll, incremental render cache, media cache, and plugin registry (Items 110-115). */
import { readdir } from "node:fs/promises";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

/** Item 110: Rehearsal timing recorder & per-slide duration report. */
export class RehearsalTracker {
  constructor() {
    this.records = [];
    this.currentSlide = null;
    this.startedAt = 0;
  }

  enterSlide(slideIndex, nowMs = Date.now()) {
    if (this.currentSlide !== null) {
      this.records.push({ slideIndex: this.currentSlide, durationMs: Math.max(0, nowMs - this.startedAt) });
    }
    this.currentSlide = slideIndex;
    this.startedAt = nowMs;
  }

  finish(nowMs = Date.now()) {
    if (this.currentSlide !== null) {
      this.records.push({ slideIndex: this.currentSlide, durationMs: Math.max(0, nowMs - this.startedAt) });
      this.currentSlide = null;
    }
    const bySlide = new Map();
    for (const r of this.records) {
      bySlide.set(r.slideIndex, (bySlide.get(r.slideIndex) ?? 0) + r.durationMs);
    }
    const perSlide = [...bySlide.entries()].map(([slideIndex, durationMs]) => ({ slideIndex, durationSec: Number((durationMs / 1000).toFixed(1)) }));
    const totalSec = Number((this.records.reduce((a, b) => a + b.durationMs, 0) / 1000).toFixed(1));
    return { totalSec, perSlide };
  }
}

/** Item 111: Slide/coordinate pin comments & Resolve review workflow. */
export class CommentThreadStore {
  constructor(initial = []) {
    this.threads = Array.isArray(initial) ? [...initial] : [];
  }

  addPin({ slideIndex, x = 0.5, y = 0.5, author = "Reviewer", text = "" }) {
    const thread = {
      id: `cmt-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
      slideIndex: Number(slideIndex ?? 0),
      x: Number(x),
      y: Number(y),
      author,
      text,
      resolved: false,
      replies: [],
      createdAt: new Date().toISOString(),
    };
    this.threads.push(thread);
    return thread;
  }

  reply(threadId, author, text) {
    const t = this.threads.find((x) => x.id === threadId);
    if (!t) return null;
    const rep = { author, text, createdAt: new Date().toISOString() };
    t.replies.push(rep);
    return t;
  }

  resolve(threadId, resolved = true) {
    const t = this.threads.find((x) => x.id === threadId);
    if (!t) return null;
    t.resolved = Boolean(resolved);
    return t;
  }

  listBySlide(slideIndex, includeResolved = false) {
    return this.threads.filter((t) => t.slideIndex === slideIndex && (includeResolved || !t.resolved));
  }
}

/** Item 113: Virtual scroll window & incremental 1-slide dirty re-render cache for 50-100 slide decks. */
export function computeVirtualWindow(totalItems, scrollTop, itemHeight, viewportHeight, overscan = 3) {
  const safeH = Math.max(1, Number(itemHeight));
  const startIndex = Math.max(0, Math.floor(scrollTop / safeH) - overscan);
  const visibleCount = Math.ceil(viewportHeight / safeH) + overscan * 2;
  const endIndex = Math.min(Math.max(0, totalItems - 1), startIndex + visibleCount);
  return { startIndex, endIndex, offsetTop: startIndex * safeH, totalHeight: totalItems * safeH };
}

export class IncrementalSlideCache {
  constructor() {
    this.cache = new Map();
  }

  renderSlide(slideKey, slidePayload, renderFn) {
    const sig = JSON.stringify(slidePayload);
    const hit = this.cache.get(slideKey);
    if (hit && hit.sig === sig) {
      return { html: hit.html, cacheHit: true };
    }
    const html = renderFn(slidePayload);
    this.cache.set(slideKey, { sig, html });
    return { html, cacheHit: false };
  }
}

/** Item 114: Media optimization cache & byte-budget guard. */
export class MediaOptimizationCache {
  constructor(maxBytes = 25 * 1024 * 1024) {
    this.maxBytes = maxBytes;
    this.map = new Map();
    this.currentBytes = 0;
  }

  put(key, buffer) {
    const buf = Buffer.isBuffer(buffer) ? buffer : Buffer.from(buffer ?? "");
    if (this.map.has(key)) {
      this.currentBytes -= this.map.get(key).length;
      this.map.delete(key);
    }
    while (this.currentBytes + buf.length > this.maxBytes && this.map.size > 0) {
      const oldest = this.map.keys().next().value;
      this.currentBytes -= this.map.get(oldest).length;
      this.map.delete(oldest);
    }
    this.map.set(key, buf);
    this.currentBytes += buf.length;
  }

  get(key) {
    return this.map.get(key) ?? null;
  }
}

/** Item 115: Plugin-based custom archetype & icon registry loader (~/.fdai/pptx-studio/plugins/). */
export async function loadExternalPlugins(pluginsDir = resolve(homedir(), ".fdai", "pptx-studio", "plugins"), registerArchetypeFn = null) {
  const loaded = [];
  try {
    const files = await readdir(pluginsDir);
    for (const f of files) {
      if (!f.endsWith(".mjs")) continue;
      const mod = await import(pathToFileURL(join(pluginsDir, f)).href);
      if (mod?.archetypes && typeof registerArchetypeFn === "function") {
        for (const [name, fn] of Object.entries(mod.archetypes)) {
          registerArchetypeFn(name, fn);
          loaded.push({ file: f, archetype: name });
        }
      }
    }
  } catch { /* plugins dir optional */ }
  return loaded;
}
