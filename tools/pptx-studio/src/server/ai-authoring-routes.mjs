/** REST API routes for Phase 4 AI Copilot & NL Authoring workflows (Items 74-85). */
import {
  AUDIENCE_PERSONAS,
  applyInplaceTextAction,
  generateDeckFromSource,
  generateVisualIrFromPrompt,
  recommendLayoutsForSlide,
  translateDeckWithAutoFit,
} from "../ai/deck-authoring.mjs";
import {
  applySelectiveIrDiff,
  computeIrPatchDiff,
  diagnoseSlideVisuals,
  generatePresenterScript,
  generateQaAndAppendixSlides,
  resolveMentionContext,
  reviewDeckStoryline,
} from "../ai/deck-review-and-diff.mjs";
import { readJsonBody, sendJson } from "./http-utils.mjs";

export async function handleAiAuthoringRoutes(req, res, pathname) {
  if (req.method === "GET" && pathname === "/api/ai/personas") {
    sendJson(res, 200, { ok: true, personas: Object.values(AUDIENCE_PERSONAS) });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/ai/generate-deck") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, ir: generateDeckFromSource(body.source ?? "", body) });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/ai/recommend-layouts") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, recommendations: recommendLayoutsForSlide(body.slide ?? {}) });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/ai/inplace-action") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, text: applyInplaceTextAction(body.text ?? "", body.action, body) });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/ai/visual-debug") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, ...diagnoseSlideVisuals(body.slide ?? {}, body.slideIndex ?? 0) });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/ai/review-storyline") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, ...reviewDeckStoryline(body.ir ?? {}) });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/ai/presenter-script") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, scripts: generatePresenterScript(body.ir ?? {}, body) });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/ai/generate-qa") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, slides: generateQaAndAppendixSlides(body.ir ?? {}, body) });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/ai/nl-visual") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, patch: generateVisualIrFromPrompt(body.prompt ?? "") });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/ai/diff-apply") {
    const body = await readJsonBody(req);
    const diff = computeIrPatchDiff(body.beforeSlide ?? {}, body.afterSlide ?? {});
    const merged = applySelectiveIrDiff(body.beforeSlide ?? {}, diff, body.acceptedKeys ?? []);
    sendJson(res, 200, { ok: true, diff, slide: merged });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/ai/resolve-mentions") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, ...resolveMentionContext(body.prompt ?? "", body) });
    return true;
  }
  if (req.method === "POST" && pathname === "/api/ai/translate-deck") {
    const body = await readJsonBody(req);
    sendJson(res, 200, { ok: true, ...translateDeckWithAutoFit(body.ir ?? {}, body.targetLang ?? "en") });
    return true;
  }
  return false;
}
