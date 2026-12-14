/**
 * HTTP & SSE routes for Copilot CLI conversational slide drafting,
 * layout recommendation, element generation, and per-deck chat history.
 */
import { DEFAULT_POLICY_PATH, loadDefaultPolicy } from "../cli.mjs";
import { formatPolicyPromptBlock, runCopyGuard } from "../copy-guard.mjs";
import {
  buildConversationalDraftPrompt,
  clearDeckChatHistory,
  extractJsonObject,
  generateElementResult,
  getCopilotCliStatus,
  loadDeckChatHistory,
  normalizeDraftSlide,
  recommendLayoutsHeuristic,
  runCopilotCliPrompt,
  saveDeckChatHistory,
} from "../copilot-bridge.mjs";
import { normalizeChartSpec, renderChartSvg } from "../assets/chart-renderer.mjs";
import { resolveTheme } from "../themes.mjs";
import { readJsonBody, sendJson } from "./http-utils.mjs";

function writeSse(res, event, data) {
  if (res.writableEnded) return;
  res.write(`event: ${event}\ndata: ${JSON.stringify(data)}\n\n`);
}

export async function handleCopilotRoutes(req, res, pathname) {
  if (req.method === "GET" && pathname === "/api/copilot/status") {
    const status = await getCopilotCliStatus();
    sendJson(res, 200, { ok: true, ...status });
    return true;
  }

  const chatMatch = pathname.match(/^\/api\/copilot\/chat\/([^/]+)$/);
  if (chatMatch) {
    const deckId = decodeURIComponent(chatMatch[1]);
    if (req.method === "GET") {
      const messages = await loadDeckChatHistory(deckId);
      sendJson(res, 200, { ok: true, deckId, messages });
      return true;
    }
    if (req.method === "DELETE") {
      await clearDeckChatHistory(deckId);
      sendJson(res, 200, { ok: true, deckId });
      return true;
    }
  }

  if (req.method === "POST" && pathname === "/api/copilot/recommend-layout") {
    const body = await readJsonBody(req, 1024 * 1024);
    const slide = body.slide ?? {};
    const draftText = String(body.draftText ?? "");
    const useAi = Boolean(body.useAi);
    const heuristic = recommendLayoutsHeuristic(slide, draftText);

    if (!useAi) {
      sendJson(res, 200, { ok: true, source: "heuristic", recommendations: heuristic });
      return true;
    }

    try {
      const prompt = [
        "Recommend the top 3 best slide archetypes from FDAI PPTX Studio for this slide draft.",
        "Return ONLY valid JSON: {\"recommendations\":[{\"archetype\":\"...\",\"score\":92,\"reason\":\"한 줄 이유\"}]}",
        `Draft text: ${draftText}`,
        `Current slide JSON: ${JSON.stringify(slide).slice(0, 1800)}`,
      ].join("\n\n");
      const out = await runCopilotCliPrompt({ prompt, model: body.model ?? "", timeoutMs: 45000 });
      const parsed = extractJsonObject(out.text);
      const recs = Array.isArray(parsed?.recommendations) && parsed.recommendations.length > 0
        ? parsed.recommendations.slice(0, 3)
        : heuristic;
      sendJson(res, 200, { ok: true, source: "copilot", recommendations: recs });
    } catch {
      sendJson(res, 200, { ok: true, source: "heuristic-fallback", recommendations: heuristic });
    }
    return true;
  }

  if (req.method === "POST" && pathname === "/api/copilot/generate-element") {
    const body = await readJsonBody(req, 1024 * 1024);
    const kind = ["chart", "svg", "capture"].includes(body.kind) ? body.kind : "chart";
    const prompt = String(body.prompt ?? "").trim();
    if (!prompt) {
      sendJson(res, 400, { ok: false, error: "자연어 생성 요청을 입력하세요." });
      return true;
    }
    const theme = resolveTheme(body.themeId ?? "copilot-luminous");
    const ac = new AbortController();
    req.on("close", () => ac.abort());

    const result = await generateElementResult({
      kind,
      prompt,
      currentSlide: body.currentSlide ?? null,
      theme,
      model: body.model ?? "",
      signal: ac.signal,
    });
    sendJson(res, 200, { ok: true, ...result });
    return true;
  }

  if (req.method === "POST" && pathname === "/api/copilot/chat") {
    const body = await readJsonBody(req, 2 * 1024 * 1024);
    const deckId = typeof body.deckId === "string" ? body.deckId : "";
    const userMessage = String(body.message ?? "").trim();
    if (!userMessage) {
      sendJson(res, 400, { ok: false, error: "메시지를 입력하세요." });
      return true;
    }

    const prior = Array.isArray(body.messages) ? body.messages : (deckId ? await loadDeckChatHistory(deckId) : []);
    const nextHistory = [...prior, { role: "user", content: userMessage, ts: new Date().toISOString() }];
    const policy = await loadDefaultPolicy(DEFAULT_POLICY_PATH).catch(() => null);
    const policyBlock = policy ? formatPolicyPromptBlock(policy, "executive") : "";
    const theme = resolveTheme(body.currentIr?.theme ?? "copilot-luminous");

    res.writeHead(200, {
      "Content-Type": "text/event-stream; charset=utf-8",
      "Cache-Control": "no-cache, no-transform",
      Connection: "keep-alive",
    });

    const ac = new AbortController();
    req.on("close", () => ac.abort());

    writeSse(res, "status", { message: "Copilot CLI에 요청을 전달했습니다..." });

    try {
      const prompt = buildConversationalDraftPrompt({
        messages: nextHistory,
        currentIr: body.currentIr ?? null,
        activeSlideIndex: Number(body.activeSlideIndex ?? 0),
        policyBlock,
      });

      const out = await runCopilotCliPrompt({
        prompt,
        model: body.model ?? "",
        signal: ac.signal,
        onStatus: (message) => writeSse(res, "status", { message }),
        onDelta: (delta) => writeSse(res, "delta", { delta }),
      });

      const parsed = extractJsonObject(out.text);
      const deckTitle = parsed?.deckTitle || body.currentIr?.meta?.title || "Presentation";
      const outline = Array.isArray(parsed?.outline)
        ? parsed.outline.slice(0, 15).map((item, idx) => ({
            archetype: item?.archetype || item?.slide?.archetype || "dark-statement",
            reason: String(item?.reason ?? "내용 구조에 적합한 레이아웃").slice(0, 140),
            summary: String(item?.summary ?? "").slice(0, 180),
            slide: normalizeDraftSlide(item?.slide ?? item, idx, deckTitle),
          }))
        : [];

      let elementSuggestion = null;
      if (parsed?.elementSuggestion && typeof parsed.elementSuggestion === "object") {
        const es = parsed.elementSuggestion;
        if (es.kind === "chart" && es.chartSpec) {
          const spec = normalizeChartSpec(es.chartSpec);
          elementSuggestion = {
            kind: "chart",
            spec,
            svg: renderChartSvg(spec, theme),
            name: spec.title,
          };
        } else if (es.kind === "capture" && es.capturePlan) {
          elementSuggestion = { kind: "capture", plan: es.capturePlan };
        } else {
          elementSuggestion = { kind: es.kind || "svg", prompt: String(es.prompt || userMessage) };
        }
      }

      const copyCheck = policy && outline.length > 0
        ? runCopyGuard({ meta: { title: deckTitle }, slides: outline.map((o) => o.slide) }, policy)
        : null;

      const replyText = parsed?.reply || out.text || "초안을 구성했습니다.";
      const assistantRecord = {
        role: "assistant",
        content: replyText,
        mode: parsed?.mode ?? (outline.length > 0 ? "outline" : "advice"),
        deckTitle,
        outline,
        elementSuggestion,
        copyPassed: copyCheck ? copyCheck.passed : true,
        ts: new Date().toISOString(),
      };

      const savedMessages = [...nextHistory, assistantRecord];
      if (deckId) {
        await saveDeckChatHistory(deckId, savedMessages).catch(() => {});
      }

      writeSse(res, "done", { ok: true, message: assistantRecord });
      res.end();
    } catch (err) {
      writeSse(res, "error", { ok: false, error: err.message ?? String(err) });
      res.end();
    }
    return true;
  }

  return false;
}
