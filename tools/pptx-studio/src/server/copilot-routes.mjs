/**
 * HTTP & SSE routes for Copilot CLI conversational slide drafting,
 * layout recommendation, element generation, and per-deck chat history.
 */
import { DEFAULT_POLICY_PATH, loadDefaultPolicy } from "../cli.mjs";
import { formatPolicyPromptBlock, runCopyGuard } from "../copy-guard.mjs";
import {
  buildConversationalDraftPrompt,
  clearDeckChatHistory,
  createTwoChannelStreamParser,
  extractJsonObject,
  generateElementResult,
  getCopilotCliStatus,
  loadDeckChatHistory,
  normalizeChatMessages,
  normalizeDraftSlide,
  parseConversationalResponse,
  recommendLayoutsHeuristic,
  runCopilotCliPrompt,
  saveDeckChatHistory,
  VALID_ARCHETYPES,
} from "../copilot-bridge.mjs";
import { normalizeChartSpec, renderChartSvg } from "../assets/chart-renderer.mjs";
import { sanitizeSvg } from "../assets/svg-sanitizer.mjs";
import { resolveTheme } from "../themes.mjs";
import { readJsonBody, sendJson } from "./http-utils.mjs";

const VALID_ARCH_SET = new Set(VALID_ARCHETYPES);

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

    const prior = Array.isArray(body.messages) ? normalizeChatMessages(body.messages) : (deckId ? await loadDeckChatHistory(deckId) : []);
    const nextHistory = [...prior, { role: "user", content: userMessage, ts: new Date().toISOString() }];
    const policy = await loadDefaultPolicy(DEFAULT_POLICY_PATH).catch(() => null);
    const policyBlock = policy ? formatPolicyPromptBlock(policy, "executive") : "";
    const theme = resolveTheme(body.currentIr?.theme ?? "copilot-luminous");

    req.socket?.setNoDelay?.(true);
    res.writeHead(200, {
      "Content-Type": "text/event-stream; charset=utf-8",
      "Cache-Control": "no-cache, no-transform",
      Connection: "keep-alive",
      "X-Accel-Buffering": "no",
    });
    res.flushHeaders?.();
    res.write(": connected\n\n");

    const ac = new AbortController();
    req.on("close", () => ac.abort());

    writeSse(res, "status", { message: "Copilot CLI 세션을 시작하는 중..." });

    try {
      const prompt = buildConversationalDraftPrompt({
        messages: nextHistory,
        currentIr: body.currentIr ?? null,
        activeSlideIndex: Number(body.activeSlideIndex ?? 0),
        policyBlock,
      });

      const streamParser = createTwoChannelStreamParser({
        onTextDelta: (delta) => writeSse(res, "delta", { delta }),
        onActionStart: (message) => writeSse(res, "phase", { phase: "structuring", message }),
      });

      const out = await runCopilotCliPrompt({
        prompt,
        model: body.model ?? "",
        signal: ac.signal,
        onMeta: (meta) => writeSse(res, "meta", meta),
        onStatus: (message) => writeSse(res, "status", { message }),
        onDelta: (delta) => streamParser.push(delta),
      });
      streamParser.flush();

      const { replyText: parsedReply, actionJson: parsed } = parseConversationalResponse(out.text);
      const deckTitle = parsed?.deckTitle || body.currentIr?.meta?.title || "Presentation";
      const outline = Array.isArray(parsed?.outline)
        ? parsed.outline.slice(0, 15).map((item, idx) => ({
            archetype: item?.archetype || item?.slide?.archetype || "dark-statement",
            reason: String(item?.reason ?? "내용 구조에 적합한 레이아웃").slice(0, 140),
            summary: String(item?.summary ?? "").slice(0, 180),
            slide: normalizeDraftSlide(item?.slide ?? item, idx, deckTitle),
          }))
        : [];

      const recommendations = Array.isArray(parsed?.recommendations)
        ? parsed.recommendations
            .filter((r) => r && VALID_ARCH_SET.has(r.archetype))
            .slice(0, 3)
            .map((r) => ({
              archetype: r.archetype,
              score: Math.max(50, Math.min(99, Math.round(Number(r.score ?? 85)))),
              reason: String(r.reason ?? "").slice(0, 160),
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
        } else if (es.kind === "svg" && typeof es.svg === "string" && es.svg.trim()) {
          const cleanSvg = sanitizeSvg(es.svg);
          elementSuggestion = cleanSvg
            ? { kind: "svg", svg: cleanSvg, name: String(es.name || "AI 벡터 그래픽").slice(0, 60) }
            : { kind: "svg", prompt: String(es.prompt || userMessage) };
        } else if (es.kind === "capture" && es.capturePlan) {
          elementSuggestion = { kind: "capture", plan: es.capturePlan };
        } else {
          elementSuggestion = { kind: es.kind || "svg", prompt: String(es.prompt || userMessage) };
        }
      }

      const copyCheck = policy && outline.length > 0
        ? runCopyGuard({ meta: { title: deckTitle }, slides: outline.map((o) => o.slide) }, policy)
        : null;

      const replyText = parsedReply || parsed?.reply || "요청하신 구성을 준비했습니다.";
      const assistantRecord = {
        role: "assistant",
        content: replyText,
        model: out.model || "",
        mode: parsed?.mode ?? (outline.length > 0 ? "outline" : recommendations.length > 0 ? "recommendations" : "advice"),
        deckTitle,
        outline,
        recommendations,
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
