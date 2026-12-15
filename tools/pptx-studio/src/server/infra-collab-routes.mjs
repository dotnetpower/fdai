/** Server routes for collaboration pin comments (disk-persisted), rehearsal tracking, external plugins, and render/media cache stats (GAP-06). */
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { homedir } from "node:os";
import { dirname, resolve } from "node:path";
import { registerArchetype } from "../archetypes/renderers.mjs";
import {
  CommentThreadStore,
  IncrementalSlideCache,
  MediaOptimizationCache,
  RehearsalTracker,
  loadExternalPlugins,
} from "../infra/presentation-collab-plugins.mjs";
import { readJsonBody, sendJson } from "./http-utils.mjs";

const DEFAULT_DATA_DIR = resolve(homedir(), ".fdai", "pptx-studio");
const DEFAULT_COMMENTS_FILE = resolve(DEFAULT_DATA_DIR, "comments.json");
const DEFAULT_PLUGINS_DIR = resolve(DEFAULT_DATA_DIR, "plugins");

export function createInfraCollabState(options = {}) {
  const commentsPath = options.commentsPath ?? DEFAULT_COMMENTS_FILE;
  const pluginsDir = options.pluginsDir ?? DEFAULT_PLUGINS_DIR;
  return {
    commentsPath,
    pluginsDir,
    commentsLoaded: false,
    comments: new CommentThreadStore([]),
    rehearsals: new Map(),
    slideCache: new IncrementalSlideCache(),
    mediaCache: new MediaOptimizationCache(),
    plugins: [],
    pluginsLoaded: false,
  };
}

async function ensureCommentsLoaded(state) {
  if (state.commentsLoaded) return;
  state.commentsLoaded = true;
  try {
    const raw = await readFile(state.commentsPath, "utf8");
    const parsed = JSON.parse(raw);
    if (Array.isArray(parsed)) {
      state.comments = new CommentThreadStore(parsed);
    }
  } catch { /* fresh comment store */ }
}

async function persistComments(state) {
  try {
    await mkdir(dirname(state.commentsPath), { recursive: true });
    await writeFile(state.commentsPath, JSON.stringify(state.comments.threads, null, 2), "utf8");
  } catch { /* non-fatal in read-only environments */ }
}

export async function initStudioPlugins(state) {
  const loaded = await loadExternalPlugins(state.pluginsDir, registerArchetype);
  state.plugins = loaded;
  state.pluginsLoaded = true;
  return loaded;
}

export async function handleInfraCollabRoutes(req, res, pathname, ctx) {
  const infra = ctx.infra;
  if (!infra) return false;

  if (req.method === "GET" && pathname === "/api/comments") {
    await ensureCommentsLoaded(infra);
    const url = new URL(req.url ?? "/api/comments", "http://127.0.0.1");
    const deckId = url.searchParams.get("deckId");
    const slideParam = url.searchParams.get("slideIndex");
    const includeResolved = url.searchParams.get("includeResolved") === "true";
    let threads = infra.comments.threads;
    if (deckId) threads = threads.filter((t) => !t.deckId || t.deckId === deckId);
    if (slideParam !== null) {
      const idx = Number(slideParam);
      threads = threads.filter((t) => t.slideIndex === idx);
    }
    if (!includeResolved) threads = threads.filter((t) => !t.resolved);
    sendJson(res, 200, { ok: true, threads });
    return true;
  }

  if (req.method === "POST" && pathname === "/api/comments") {
    await ensureCommentsLoaded(infra);
    const body = await readJsonBody(req);
    const thread = infra.comments.addPin({
      slideIndex: body.slideIndex ?? 0,
      x: body.x ?? 0.5,
      y: body.y ?? 0.5,
      author: String(body.author || "Reviewer"),
      text: String(body.text || ""),
    });
    if (body.deckId) thread.deckId = String(body.deckId);
    await persistComments(infra);
    sendJson(res, 201, { ok: true, thread });
    return true;
  }

  if (req.method === "POST" && pathname === "/api/comments/reply") {
    await ensureCommentsLoaded(infra);
    const body = await readJsonBody(req);
    const thread = infra.comments.reply(String(body.threadId ?? ""), String(body.author || "Author"), String(body.text || ""));
    if (!thread) {
      sendJson(res, 404, { ok: false, error: "Comment thread not found." });
      return true;
    }
    await persistComments(infra);
    sendJson(res, 200, { ok: true, thread });
    return true;
  }

  if (req.method === "POST" && pathname === "/api/comments/resolve") {
    await ensureCommentsLoaded(infra);
    const body = await readJsonBody(req);
    const thread = infra.comments.resolve(String(body.threadId ?? ""), body.resolved !== false);
    if (!thread) {
      sendJson(res, 404, { ok: false, error: "Comment thread not found." });
      return true;
    }
    await persistComments(infra);
    sendJson(res, 200, { ok: true, thread });
    return true;
  }

  if (req.method === "POST" && pathname === "/api/rehearsal/enter") {
    const body = await readJsonBody(req);
    const sessionId = String(body.sessionId || "default");
    let tracker = infra.rehearsals.get(sessionId);
    if (!tracker) {
      tracker = new RehearsalTracker();
      infra.rehearsals.set(sessionId, tracker);
    }
    tracker.enterSlide(Number(body.slideIndex ?? 0), Number(body.nowMs ?? Date.now()));
    sendJson(res, 200, { ok: true, sessionId, activeSlide: tracker.currentSlide });
    return true;
  }

  if (req.method === "POST" && pathname === "/api/rehearsal/finish") {
    const body = await readJsonBody(req);
    const sessionId = String(body.sessionId || "default");
    const tracker = infra.rehearsals.get(sessionId) ?? new RehearsalTracker();
    const report = tracker.finish(Number(body.nowMs ?? Date.now()));
    infra.rehearsals.delete(sessionId);
    sendJson(res, 200, { ok: true, sessionId, ...report });
    return true;
  }

  if (req.method === "GET" && pathname === "/api/plugins") {
    if (!infra.pluginsLoaded) await initStudioPlugins(infra);
    sendJson(res, 200, { ok: true, pluginsDir: infra.pluginsDir, plugins: infra.plugins });
    return true;
  }

  if (req.method === "POST" && pathname === "/api/plugins/reload") {
    const plugins = await initStudioPlugins(infra);
    sendJson(res, 200, { ok: true, pluginsDir: infra.pluginsDir, plugins });
    return true;
  }

  if (req.method === "GET" && pathname === "/api/infra/stats") {
    await ensureCommentsLoaded(infra);
    sendJson(res, 200, {
      ok: true,
      commentCount: infra.comments.threads.length,
      activeRehearsals: infra.rehearsals.size,
      slideCacheEntries: infra.slideCache.cache.size,
      mediaCacheBytes: infra.mediaCache.currentBytes,
      pluginsLoaded: infra.plugins.length,
    });
    return true;
  }

  return false;
}
