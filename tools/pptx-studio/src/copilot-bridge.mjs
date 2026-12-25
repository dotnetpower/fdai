/**
 * Local GitHub Copilot CLI (`copilot -p`) bridge for conversational slide drafting,
 * archetype layout recommendation, and natural-language chart/SVG/capture planning.
 * Uses argv-array `spawn` (shell: false), strict timeouts, cancellation, and JSON schema validation.
 */
import { execFile, spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";
import { lstat, mkdir, readFile, realpath, rename, unlink, writeFile } from "node:fs/promises";
import { homedir, tmpdir } from "node:os";
import { join, resolve, sep } from "node:path";
import { promisify } from "node:util";
import { normalizeChartSpec, renderChartSvg } from "./assets/chart-renderer.mjs";
import { sanitizeSvg } from "./assets/svg-sanitizer.mjs";
import { assertValidDeckId } from "./deck-store.mjs";
import { getUserStateDir } from "./reference-library.mjs";

const execFileAsync = promisify(execFile);

export const VALID_ARCHETYPES = [
  "cover",
  "dark-statement",
  "dual-visual-showcase",
  "dark-paradigm-shift",
  "visual-story-split",
  "ui-showcase",
  "roadmap-lanes",
  "bento-kpi",
  "chapter-morph",
  "architecture-svg",
  "icon-matrix",
  "closing",
];

const ARCHETYPE_SET = new Set(VALID_ARCHETYPES);

const ARCHETYPE_BRIEF = `
12 supported slide archetypes:
- cover: title, brandSubtitle, subtitle, coverNote
- dark-statement: title, cardTitle, cardBody, pillars[3], pillText
- dual-visual-showcase: eyebrow, title, cards[2:{title,body}], bannerText
- dark-paradigm-shift: eyebrow, title, leftColumnTitle, rightColumnTitle, leftItems[{title,body}], rightItems[{title,body}]
- visual-story-split: eyebrow, title, subtitle, bullets[], callout
- ui-showcase: eyebrow, title, subtitle, bullets[]
- roadmap-lanes: eyebrow, title, subtitle, lanes[<=4:{phase,title,period,items[]}], callouts[{label,text}]
- bento-kpi: eyebrow, title, kpis[3:{value,label,detail}], cards[2:{title,body}]
- chapter-morph: eyebrow, title, subtitle
- architecture-svg: eyebrow, title, diagramAlt, cards[3:{title,body}]
- icon-matrix: eyebrow, title, subtitle, closingTitle, bullets[], items[{title,desc}]
- closing: title, subtitle
`.trim();

let cachedStatus = null;

export async function getCopilotCliStatus({ forceRefresh = false } = {}) {
  if (cachedStatus && !forceRefresh) return cachedStatus;
  try {
    const { stdout } = await execFileAsync("copilot", ["--version"], { timeout: 6000 });
    const firstLine = String(stdout ?? "").split(/\r?\n/)[0]?.trim() || "copilot";
    cachedStatus = { available: true, version: firstLine };
  } catch (err) {
    cachedStatus = { available: false, version: null, error: err.message };
  }
  return cachedStatus;
}

/**
 * Extract the outermost JSON object from raw model text (handles markdown code fences or prose wrapping).
 * @param {string} raw
 */
export function extractJsonObject(raw) {
  const text = String(raw ?? "").trim();
  if (!text) return null;

  const fenced = text.match(/```(?:json)?\s*([\s\S]*?)```/i);
  if (fenced) {
    try {
      return JSON.parse(fenced[1].trim());
    } catch {
      // fall through
    }
  }

  try {
    return JSON.parse(text);
  } catch {
    // find balanced outermost braces
  }

  const start = text.indexOf("{");
  if (start < 0) return null;
  let depth = 0;
  let inStr = false;
  let escaped = false;
  for (let i = start; i < text.length; i += 1) {
    const ch = text[i];
    if (inStr) {
      if (escaped) escaped = false;
      else if (ch === "\\") escaped = true;
      else if (ch === '"') inStr = false;
      continue;
    }
    if (ch === '"') inStr = true;
    else if (ch === "{") depth += 1;
    else if (ch === "}") {
      depth -= 1;
      if (depth === 0) {
        try {
          return JSON.parse(text.slice(start, i + 1));
        } catch {
          return null;
        }
      }
    }
  }
  return null;
}

function parseCopilotJsonLine(line) {
  const trimmed = String(line ?? "").trim();
  if (!trimmed.startsWith("{")) return null;
  try {
    return JSON.parse(trimmed);
  } catch {
    return null;
  }
}

let cachedDisabledMcpArgs = null;

function getDisabledUserMcpArgs() {
  if (cachedDisabledMcpArgs) return cachedDisabledMcpArgs;
  const args = [];
  try {
    const cfgPath = join(homedir(), ".copilot", "mcp-config.json");
    const parsed = JSON.parse(readFileSync(cfgPath, "utf8"));
    const servers = parsed?.mcpServers && typeof parsed.mcpServers === "object" ? Object.keys(parsed.mcpServers) : [];
    for (const name of servers) {
      if (typeof name === "string" && /^[a-zA-Z0-9._-]{1,64}$/.test(name)) {
        args.push("--disable-mcp-server", name);
      }
    }
  } catch {
    // Best-effort startup speedup only; ignore if user has no mcp-config.json
  }
  cachedDisabledMcpArgs = args;
  return args;
}

/**
 * Incremental 2-channel parser for conversational Copilot streams:
 * - Channel 1 (visible prose): streams Korean Markdown tokens immediately via `onTextDelta`
 * - Channel 2 (structured action): hides ```fdai-action / ```json fenced blocks (or raw JSON-first output)
 *   and triggers `onActionStart` so users never see raw JSON syntax flicker inside chat bubbles.
 */
export function createTwoChannelStreamParser({ onTextDelta = null, onActionStart = null } = {}) {
  let pending = "";
  let emittedProse = false;
  let inAction = false;

  const enterAction = (reason) => {
    if (inAction) return;
    inAction = true;
    onActionStart?.(reason);
  };

  const emitProse = (text) => {
    if (!text) return;
    if (!emittedProse && text.trim()) emittedProse = true;
    onTextDelta?.(text);
  };

  const isPotentialFencePrefix = (tail) => {
    const lower = tail.toLowerCase();
    const targets = ["```fdai-action", "```json"];
    for (const t of targets) {
      if (t.startsWith(lower)) return true;
    }
    return false;
  };

  return {
    push(chunk) {
      if (inAction || !chunk) return;
      pending += String(chunk);

      // If model outputs raw JSON immediately without prose, hide it cleanly
      if (!emittedProse) {
        const trimmedStart = pending.trimStart();
        if (!trimmedStart) return;
        if (trimmedStart.startsWith("{")) {
          pending = "";
          enterAction("응답 구조를 분석하는 중...");
          return;
        }
      }

      // Detect complete action fence start (```fdai-action or ```json)
      const fenceMatch = pending.match(/```(?:fdai-action|json)\b/i);
      if (fenceMatch && fenceMatch.index !== undefined) {
        const before = pending.slice(0, fenceMatch.index).replace(/\s+$/, "");
        if (before) emitProse(before);
        pending = "";
        enterAction("슬라이드 초안·레이아웃 카드를 조립하는 중...");
        return;
      }

      // Hold back a potential partial fence prefix starting at the last backtick
      const lastTick = pending.lastIndexOf("`");
      if (lastTick >= 0) {
        // Check backwards for contiguous backticks (up to 3)
        let startTick = lastTick;
        while (startTick > 0 && pending[startTick - 1] === "`" && lastTick - startTick < 2) {
          startTick -= 1;
        }
        const tail = pending.slice(startTick);
        if (tail.length <= 16 && isPotentialFencePrefix(tail)) {
          const safe = pending.slice(0, startTick);
          if (safe) emitProse(safe);
          pending = tail;
          return;
        }
      }

      emitProse(pending);
      pending = "";
    },
    flush() {
      if (!inAction && pending) {
        emitProse(pending);
        pending = "";
      }
    },
    isInAction() {
      return inAction;
    },
  };
}

/**
 * Split a completed 2-channel conversational response into clean Korean Markdown prose
 * and optional structured action JSON (```fdai-action / ```json or raw JSON fallback).
 */
export function parseConversationalResponse(rawText) {
  const text = String(rawText ?? "").trim();
  if (!text) return { replyText: "", actionJson: null };

  // Prefer explicit ```fdai-action block, then trailing ```json block
  const actionFenceRe = /```fdai-action\s*([\s\S]*?)```/i;
  const actionMatch = text.match(actionFenceRe);
  if (actionMatch) {
    const actionJson = extractJsonObject(actionMatch[1]);
    const replyText = text.replace(actionFenceRe, "").trim() || String(actionJson?.reply ?? "").trim();
    return { replyText, actionJson };
  }

  const jsonFenceRe = /```json\s*([\s\S]*?)```/i;
  const jsonMatch = text.match(jsonFenceRe);
  if (jsonMatch) {
    const actionJson = extractJsonObject(jsonMatch[1]);
    const stripped = text.replace(jsonFenceRe, "").trim();
    const replyText = stripped || String(actionJson?.reply ?? "").trim();
    return { replyText, actionJson };
  }

  // Fallback: model returned raw JSON only
  if (text.startsWith("{")) {
    const actionJson = extractJsonObject(text);
    if (actionJson && typeof actionJson === "object") {
      return { replyText: String(actionJson.reply ?? "").trim(), actionJson };
    }
  }

  return { replyText: text, actionJson: null };
}

/**
 * Execute a non-interactive prompt via local `copilot -p` with JSONL streaming,
 * strict non-shell argv execution, tool lockout, timeout, and AbortSignal cancellation.
 */
export function runCopilotCliPrompt({
  prompt,
  model = "",
  timeoutMs = 95000,
  signal = null,
  onDelta = null,
  onStatus = null,
  onMeta = null,
  spawnFn = spawn,
}) {
  return new Promise((resolvePromise, rejectPromise) => {
    const args = [
      "-p",
      String(prompt ?? ""),
      "--output-format",
      "json",
      "--stream",
      "on",
      "--disable-builtin-mcps",
      "--no-ask-user",
      "--no-custom-instructions",
      "--no-auto-update",
      "--reasoning-effort",
      "low",
      ...getDisabledUserMcpArgs(),
      "--available-tools",
      "",
    ];
    const cleanModel = String(model ?? "").trim();
    if (cleanModel && cleanModel !== "auto" && /^[a-zA-Z0-9._-]+$/.test(cleanModel)) {
      args.push("--model", cleanModel);
    }

    const child = spawnFn("copilot", args, {
      shell: false,
      cwd: tmpdir(),
      stdio: ["ignore", "pipe", "pipe"],
      env: { ...process.env, NO_COLOR: "1" },
    });

    let stdoutBuf = "";
    let stderrBuf = "";
    let rawFallback = "";
    let finalAssistantText = "";
    let streamedDeltaText = "";
    let activeModel = cleanModel && cleanModel !== "auto" ? cleanModel : "";
    let settled = false;

    const finish = (fn, val) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      if (signal) signal.removeEventListener("abort", onAbort);
      fn(val);
    };

    const killChild = () => {
      try {
        child.kill("SIGTERM");
      } catch {
        // ignore
      }
      setTimeout(() => {
        try {
          child.kill("SIGKILL");
        } catch {
          // ignore
        }
      }, 800).unref();
    };

    const onAbort = () => {
      killChild();
      finish(rejectPromise, new Error("사용자에 의해 Copilot 생성이 취소되었습니다."));
    };
    if (signal) {
      if (signal.aborted) return onAbort();
      signal.addEventListener("abort", onAbort, { once: true });
    }

    const timer = setTimeout(() => {
      killChild();
      finish(rejectPromise, new Error(`Copilot CLI 응답 시간이 초과되었습니다 (${Math.round(timeoutMs / 1000)}초).`));
    }, timeoutMs);

    const resolveSuccess = (code = 0) => {
      const text = (finalAssistantText || streamedDeltaText || rawFallback).trim();
      finish(resolvePromise, { text, model: activeModel, stderr: stderrBuf.trim(), exitCode: code });
    };

    const handleEvent = (ev) => {
      const type = String(ev?.type ?? "");
      if (type === "assistant.message_delta") {
        const delta = ev?.data?.deltaContent ?? ev?.data?.delta ?? "";
        if (typeof delta === "string" && delta) {
          streamedDeltaText += delta;
          onDelta?.(delta);
        }
      } else if (type === "assistant.message") {
        const content = ev?.data?.content ?? ev?.content ?? "";
        if (typeof content === "string" && content.trim()) {
          finalAssistantText = content;
        }
        const m = ev?.data?.model;
        if (typeof m === "string" && m) {
          activeModel = m;
          onMeta?.({ model: activeModel });
        }
      } else if (type === "session.model_change" || type === "model.call_start") {
        const m = ev?.data?.newModel ?? ev?.data?.model ?? "";
        if (typeof m === "string" && m) {
          activeModel = m;
          onMeta?.({ model: activeModel });
        }
        if (type === "model.call_start") {
          onStatus?.("AI 모델 응답 생성 중...");
        }
      } else if (type === "session.start") {
        onStatus?.("Copilot 세션 연결됨...");
      } else if (type === "assistant.reasoning_delta") {
        onStatus?.("발표 구성 방향을 정리하는 중...");
      } else if (type === "assistant.message_start") {
        onStatus?.("응답을 작성하는 중...");
      } else if (type === "result") {
        // Resolve promptly once CLI emits final result so teardown latency doesn't stall UX
        if (finalAssistantText || streamedDeltaText) {
          resolveSuccess(Number(ev?.exitCode ?? 0));
        }
      } else if (type === "error" || type === "session.error") {
        const msg = ev?.data?.message ?? ev?.message ?? "Copilot CLI error";
        onStatus?.(`오류: ${msg}`);
      }
    };

    child.stdout?.on("data", (chunk) => {
      const str = chunk.toString("utf8");
      rawFallback += str;
      stdoutBuf += str;
      const lines = stdoutBuf.split(/\r?\n/);
      stdoutBuf = lines.pop() ?? "";
      for (const line of lines) {
        const ev = parseCopilotJsonLine(line);
        if (ev) handleEvent(ev);
      }
    });

    child.stderr?.on("data", (chunk) => {
      stderrBuf += chunk.toString("utf8");
    });

    child.on("error", (err) => {
      finish(rejectPromise, new Error(`Copilot CLI 실행 실패: ${err.message}`));
    });

    child.on("close", (code) => {
      if (stdoutBuf.trim()) {
        const ev = parseCopilotJsonLine(stdoutBuf);
        if (ev) handleEvent(ev);
      }
      const text = (finalAssistantText || streamedDeltaText || rawFallback).trim();
      if (code !== 0 && !text) {
        finish(rejectPromise, new Error(stderrBuf.trim() || `Copilot CLI exited with code ${code}`));
        return;
      }
      resolveSuccess(code ?? 0);
    });
  });
}

/**
 * Deterministic local heuristic layout recommender (instant, zero latency, and safe offline fallback).
 * Inspects both textual cues AND structural slide fields (cards, kpis, lanes, items, comparison pairs).
 */
export function recommendLayoutsHeuristic(slide = {}, draftText = "") {
  const cardTexts = (slide.cards ?? []).map((c) => `${c?.title ?? ""} ${c?.body ?? ""}`).join(" ");
  const kpiTexts = (slide.kpis ?? []).map((k) => `${k?.value ?? ""} ${k?.label ?? ""} ${k?.detail ?? ""}`).join(" ");
  const laneTexts = (slide.lanes ?? []).map((l) => `${l?.phase ?? ""} ${l?.title ?? ""} ${(l?.items ?? []).join(" ")}`).join(" ");
  const itemTexts = (slide.items ?? []).map((it) => `${it?.title ?? ""} ${it?.desc ?? ""}`).join(" ");
  const pairTexts = [...(slide.leftItems ?? []), ...(slide.rightItems ?? [])]
    .map((it) => `${it?.title ?? ""} ${it?.body ?? ""}`)
    .join(" ");

  const combined = [
    draftText,
    slide.eyebrow,
    typeof slide.title === "string" ? slide.title : "",
    slide.subtitle,
    slide.cardTitle,
    slide.cardBody,
    slide.bannerText,
    slide.callout,
    (slide.pillars ?? []).join(" "),
    (slide.bullets ?? []).join(" "),
    cardTexts,
    kpiTexts,
    laneTexts,
    itemTexts,
    pairTexts,
  ]
    .filter(Boolean)
    .join(" ")
    .toLowerCase();

  const scores = new Map(
    VALID_ARCHETYPES.map((k) => [k, { archetype: k, score: 42, reason: "범용 프레젠테이션 레이아웃" }]),
  );

  const boost = (arch, delta, reason) => {
    const cur = scores.get(arch);
    if (!cur) return;
    cur.score = Math.min(97, cur.score + delta);
    cur.reason = reason;
  };

  // Structural field signals (strongest indicator of best-fit archetype)
  if ((slide.kpis?.length ?? 0) > 0) {
    boost("bento-kpi", 48, "핵심 수치(KPI) 블록이 구성되어 Bento KPI 카드 레이아웃이 최적입니다.");
  }
  if ((slide.cards?.length ?? 0) === 2) {
    boost("dual-visual-showcase", 48, "2개의 대조·핵심 카드로 구성되어 좌·우 듀얼 비주얼 비교에 최적화되어 있습니다.");
    boost("dark-paradigm-shift", 36, "두 관점을 Before / After 대비형 다크 레이아웃으로 강렬하게 부각할 수 있습니다.");
  }
  if ((slide.lanes?.length ?? 0) > 0) {
    boost("roadmap-lanes", 50, "단계별 레인 데이터가 있어 4단계 로드맵 타임라인으로 가장 명쾌하게 표현됩니다.");
  }
  if ((slide.leftItems?.length ?? 0) > 0 || (slide.rightItems?.length ?? 0) > 0) {
    boost("dark-paradigm-shift", 50, "좌·우 대비 항목이 명확해 패러다임 전환 레이아웃에 완벽히 부합합니다.");
  }
  if ((slide.items?.length ?? 0) >= 4) {
    boost("icon-matrix", 46, "다수의 기능·역량 항목이 있어 아이콘 매트릭스 그리드로 정돈하기 좋습니다.");
  }
  if ((slide.pillars?.length ?? 0) >= 2 || slide.cardBody) {
    boost("dark-statement", 40, "핵심 선언과 3개 필러 구조로 메시지 집중도를 극대화할 수 있습니다.");
  }

  // Semantic / domain keyword signals
  if (/\d+\s*(%|배|x|ms|초|분|억|만|개|건)|kpi|지표|성과|절감|향상|slo|가용성/i.test(combined)) {
    boost("bento-kpi", 36, "정량 수치·성과 지표가 포함되어 Bento KPI 카드 강조가 효과적입니다.");
  }
  if (/비교|전환|before|after|기존|패러다임|차이|vs|대비|넘어|한계|우위/i.test(combined)) {
    boost("dark-paradigm-shift", 34, "기존 방식의 한계와 새로운 접근의 우위를 극명하게 대비할 수 있습니다.");
    boost("dual-visual-showcase", 30, "두 축의 차이와 핵심 도식을 나란히 비교 설명하기 좋습니다.");
  }
  if (/로드맵|단계|phase|일정|주차|분기|마일스톤|도입|여정|추진/i.test(combined)) {
    boost("roadmap-lanes", 40, "단계별 일정과 실행 여정을 4레인 타임라인으로 선명하게 보여줍니다.");
  }
  if (/아키텍처|구조|흐름|파이프라인|제어\s*루프|다이어그램|레이어|연동|토폴로지|온톨로지|추론/i.test(combined)) {
    boost("architecture-svg", 40, "시스템 구조·온톨로지 추론 흐름을 벡터 다이어그램과 3단 요약으로 전달하기 좋습니다.");
  }
  if (/콘솔|화면|대시보드|ui|데모|스크린샷|캡처|인터페이스/i.test(combined)) {
    boost("ui-showcase", 44, "제품 라이브 화면 캡처와 핵심 설명을 균형 있게 배치할 수 있습니다.");
  }
  if (/에코시스템|기능\s*목록|매트릭스|지원|카테고리|통합|역량/i.test(combined)) {
    boost("icon-matrix", 34, "다수의 연동·기능 역량을 깔끔한 매트릭스 카드로 요약합니다.");
  }
  if (/챕터|섹션|파트|part\s*\d|다음\s*주제/i.test(combined)) {
    boost("chapter-morph", 40, "발표 흐름을 전환하는 미니멀 챕터 브리지 장표로 적합합니다.");
  }
  if (/감사|q&a|질의응답|마무리|thank/i.test(combined)) {
    boost("closing", 46, "발표를 깔끔하게 마무리하는 클로징 장표에 적합합니다.");
  }
  if (/핵심\s*메시지|문제|비전|전략|선언|왜|인사이트/i.test(combined)) {
    boost("visual-story-split", 32, "좌측 인사이트 서술과 우측 핵심 시각물을 세련되게 분할 배치합니다.");
  }

  return [...scores.values()]
    .sort((a, b) => b.score - a.score)
    .slice(0, 3);
}

/**
 * Normalize a slide draft object returned by Copilot CLI into valid Slide IR fields.
 */
export function normalizeDraftSlide(raw = {}, idx = 0, deckTitle = "Presentation") {
  const archetype = ARCHETYPE_SET.has(raw.archetype) ? raw.archetype : "dark-statement";
  const uid = `slide-ai-${Date.now().toString(36)}-${idx + 1}`;
  const slide = {
    id: uid,
    archetype,
    transition: raw.transition === "morph" ? "morph" : "fade",
    footer: deckTitle,
    speakerNotes: String(raw.speakerNotes ?? raw.summary ?? "").slice(0, 800),
    title: String(raw.title ?? `슬라이드 ${idx + 1}`).slice(0, 140),
  };

  if (raw.eyebrow) slide.eyebrow = String(raw.eyebrow).slice(0, 48);
  if (raw.subtitle) slide.subtitle = String(raw.subtitle).slice(0, 180);
  if (raw.brandSubtitle) slide.brandSubtitle = String(raw.brandSubtitle).slice(0, 80);
  if (raw.cardTitle) slide.cardTitle = String(raw.cardTitle).slice(0, 100);
  if (raw.cardBody) slide.cardBody = String(raw.cardBody).slice(0, 360);
  if (raw.pillText) slide.pillText = String(raw.pillText).slice(0, 48);
  if (raw.bannerText) slide.bannerText = String(raw.bannerText).slice(0, 160);
  if (raw.callout) slide.callout = String(raw.callout).slice(0, 180);
  if (Array.isArray(raw.pillars) && raw.pillars.length) {
    slide.pillars = raw.pillars.slice(0, 4).map((p) => String(p).slice(0, 60));
  }
  if (Array.isArray(raw.bullets) && raw.bullets.length) {
    slide.bullets = raw.bullets.slice(0, 5).map((b) => String(b).slice(0, 120));
  }
  if (Array.isArray(raw.kpis) && raw.kpis.length) {
    slide.kpis = raw.kpis.slice(0, 3).map((k) => ({
      value: String(k?.value ?? "—").slice(0, 24),
      label: String(k?.label ?? "지표").slice(0, 40),
      detail: String(k?.detail ?? "").slice(0, 80),
    }));
  }
  if (Array.isArray(raw.cards) && raw.cards.length) {
    slide.cards = raw.cards.slice(0, 4).map((c) => ({
      title: String(c?.title ?? "항목").slice(0, 80),
      body: String(c?.body ?? "").slice(0, 240),
    }));
  }
  if (Array.isArray(raw.lanes) && raw.lanes.length) {
    slide.lanes = raw.lanes.slice(0, 4).map((l, li) => ({
      phase: String(l?.phase ?? `Phase ${li + 1}`).slice(0, 24),
      title: String(l?.title ?? "단계").slice(0, 60),
      period: String(l?.period ?? "").slice(0, 24),
      items: Array.isArray(l?.items) ? l.items.slice(0, 4).map((it) => String(it).slice(0, 80)) : [],
    }));
  }
  if (Array.isArray(raw.leftItems) && raw.leftItems.length) {
    slide.leftColumnTitle = String(raw.leftColumnTitle ?? "기존 접근").slice(0, 60);
    slide.leftItems = raw.leftItems.slice(0, 4).map((it) => ({
      title: String(it?.title ?? "").slice(0, 70),
      body: String(it?.body ?? "").slice(0, 160),
    }));
  }
  if (Array.isArray(raw.rightItems) && raw.rightItems.length) {
    slide.rightColumnTitle = String(raw.rightColumnTitle ?? "개선 접근").slice(0, 60);
    slide.rightItems = raw.rightItems.slice(0, 4).map((it) => ({
      title: String(it?.title ?? "").slice(0, 70),
      body: String(it?.body ?? "").slice(0, 160),
    }));
  }
  if (Array.isArray(raw.items) && raw.items.length) {
    slide.items = raw.items.slice(0, 8).map((it) => ({
      title: String(it?.title ?? "").slice(0, 50),
      desc: String(it?.desc ?? "").slice(0, 100),
    }));
  }
  return slide;
}

export function buildConversationalDraftPrompt({ messages = [], currentIr = null, activeSlideIndex = 0, policyBlock = "" }) {
  const deckTitle = currentIr?.meta?.title ?? "새 프레젠테이션";
  const slides = currentIr?.slides ?? [];
  const activeSlide = slides[activeSlideIndex] ?? null;
  const currentOutline = slides
    .map((s, i) => `${i + 1}. [${s.archetype}] ${typeof s.title === "string" ? s.title : ""}${i === activeSlideIndex ? "  <-- ACTIVE SLIDE" : ""}`)
    .join("\n");
  const activeSlideBrief = activeSlide
    ? `Active slide #${activeSlideIndex + 1} details: ${JSON.stringify({
        archetype: activeSlide.archetype,
        eyebrow: activeSlide.eyebrow,
        title: activeSlide.title,
        subtitle: activeSlide.subtitle,
        bullets: activeSlide.bullets,
        kpis: activeSlide.kpis,
        cards: activeSlide.cards,
        speakerNotes: activeSlide.speakerNotes,
      }).slice(0, 1400)}`
    : "";
  const history = messages.slice(-8).map((m) => `${m.role === "user" ? "User" : "Assistant"}: ${m.content}`).join("\n");

  return [
    "You are FDAI PPTX Studio AI Copilot, an executive keynote presentation architect speaking Korean.",
    "RESPONSE FORMAT (CRITICAL — FOLLOW EXACTLY):",
    "1. FIRST, write a concise, friendly, natural Korean Markdown reply (2~5 sentences or short bullet points) directly answering the user. Do NOT wrap your conversational reply in JSON.",
    "2. SECOND, ONLY when proposing slide drafts, layout recommendations, or chart/SVG/capture elements, append ONE fenced block at the very end using the exact tag ```fdai-action containing valid JSON:",
    "```fdai-action",
    `{
  "mode": "outline" | "replace_slide" | "insert_slides" | "recommendations" | "element" | "advice",
  "deckTitle": "제안 덱 제목 (선택)",
  "outline": [
    {
      "archetype": "one of the 12 archetypes",
      "reason": "이 레이아웃을 추천하는 한 줄 이유",
      "summary": "장표 핵심 요약",
      "slide": { "archetype": "...", "title": "...", "subtitle": "...", "eyebrow": "...", "kpis": [], "cards": [], "pillars": [], "bullets": [], "lanes": [], "speakerNotes": "..." }
    }
  ],
  "recommendations": [
    { "archetype": "one of the 12 archetypes", "score": 92, "reason": "추천 이유 한 줄" }
  ],
  "elementSuggestion": {
    "kind": "chart" | "svg" | "capture" | "callout",
    "prompt": "요소 생성 지시",
    "chartSpec": { "type": "bar|horizontal-bar|line|donut|comparison", "title": "...", "subtitle": "...", "unit": "...", "data": [{"label": "...", "value": 100, "highlight": false}] },
    "capturePlan": { "url": "http://127.0.0.1:5290/...", "label": "...", "viewportWidth": 1440, "viewportHeight": 900 }
  }
}`,
    "```",
    "Omit unused fields (outline / recommendations / elementSuggestion) inside ```fdai-action, and omit the entire ```fdai-action block for pure Q&A or copywriting advice.",
    policyBlock ? `Editorial policy rules:\n${policyBlock}` : "",
    ARCHETYPE_BRIEF,
    `Current deck title: ${deckTitle}`,
    currentOutline ? `Current slide outline:\n${currentOutline}` : "Current deck is empty.",
    activeSlideBrief,
    "Conversation history:",
    history,
  ].filter(Boolean).join("\n\n");
}

export function buildElementGenerationPrompt({ kind, userPrompt, currentSlide = null, theme = null }) {
  const slideContext = currentSlide ? `Slide title: ${currentSlide.title ?? ""}, archetype: ${currentSlide.archetype ?? ""}` : "";
  const themeAccent = theme?.palette?.accent1 ?? "2563EB";

  if (kind === "chart") {
    return [
      "You are a data visualization expert. Return ONLY a valid JSON object matching ChartSpec (no markdown prose).",
      slideContext,
      `User request: ${userPrompt}`,
      `Schema:
{
  "reply": "생성한 차트 설명 (1~2문장 한국어)",
  "spec": {
    "type": "bar" | "horizontal-bar" | "line" | "donut" | "comparison",
    "title": "차트 제목",
    "subtitle": "보조 설명",
    "unit": "단위 (예: %, 억, ms, 건)",
    "primaryLabel": "비교 차트 주 항목 라벨",
    "compareLabel": "비교 차트 기준 항목 라벨",
    "dark": false,
    "data": [{ "label": "항목명", "value": 85, "compareValue": 50, "highlight": false }]
  }
}`,
    ].join("\n\n");
  }

  if (kind === "svg") {
    return [
      "You are a keynote vector illustrator. Return ONLY a valid JSON object with a clean, self-contained SVG (no scripts, no external links, viewBox=\"0 0 960 540\").",
      `Primary theme accent hex: #${themeAccent}. Use clean modern typography (Segoe UI, Pretendard, sans-serif), generous whitespace, crisp rounded cards, connectors, and icons.`,
      slideContext,
      `User request: ${userPrompt}`,
      `Schema:
{
  "reply": "생성한 그래픽 설명 (1~2문장 한국어)",
  "name": "요소 이름",
  "caption": "짧은 캡션",
  "svg": "<svg xmlns=\\"http://www.w3.org/2000/svg\\" viewBox=\\"0 0 960 540\\">...</svg>"
}`,
    ].join("\n\n");
  }

  return [
    "You are a browser capture planner for FDAI PPTX Studio. Interpret the user request into a structured Playwright capture plan. Return ONLY a valid JSON object.",
    "Default local FDAI Console runs at http://127.0.0.1:5290 (routes include /overview/dashboard, /governance/rules, /governance/blast-radius, /operations/monitoring, /evidence/audit).",
    slideContext,
    `User request: ${userPrompt}`,
    `Schema:
{
  "reply": "캡처 계획 요약 (1~2문장 한국어)",
  "plan": {
    "url": "http://127.0.0.1:5290/...",
    "label": "캡처 라벨",
    "viewportWidth": 1440,
    "viewportHeight": 900,
    "selector": "",
    "waitMs": 1200,
    "reason": "이 화면을 캡처하는 이유"
  }
}`,
  ].join("\n\n");
}

export async function generateElementResult({ kind, prompt, currentSlide, theme, model, signal, onDelta, spawnFn }) {
  const fullPrompt = buildElementGenerationPrompt({ kind, userPrompt: prompt, currentSlide, theme });
  const res = await runCopilotCliPrompt({ prompt: fullPrompt, model, signal, onDelta, spawnFn });
  const parsed = extractJsonObject(res.text);
  if (!parsed) {
    throw new Error("Copilot 응답에서 유효한 JSON 스펙을 추출하지 못했습니다.");
  }

  if (kind === "chart") {
    const spec = normalizeChartSpec(parsed.spec ?? parsed);
    const svg = renderChartSvg(spec, theme);
    return { kind: "chart", reply: parsed.reply || "차트를 생성했습니다.", spec, svg, name: spec.title };
  }

  if (kind === "svg") {
    const cleanSvg = sanitizeSvg(parsed.svg ?? res.text);
    if (!cleanSvg) throw new Error("생성된 SVG가 보안 검증을 통과하지 못했습니다.");
    return {
      kind: "svg",
      reply: parsed.reply || "벡터 그래픽을 생성했습니다.",
      svg: cleanSvg,
      name: String(parsed.name || "AI 벡터 그래픽").slice(0, 60),
      caption: String(parsed.caption || "").slice(0, 120),
    };
  }

  const plan = parsed.plan ?? parsed;
  return {
    kind: "capture",
    reply: parsed.reply || "브라우저 캡처 계획을 준비했습니다. 대상 URL 확인 후 캡처를 실행하세요.",
    plan: {
      url: String(plan.url ?? "http://127.0.0.1:5290/overview/dashboard").trim(),
      label: String(plan.label ?? "화면 캡처").slice(0, 80),
      viewportWidth: Math.max(640, Math.min(1920, Number(plan.viewportWidth ?? 1440))),
      viewportHeight: Math.max(400, Math.min(1200, Number(plan.viewportHeight ?? 900))),
      selector: String(plan.selector ?? "").trim().slice(0, 160),
      waitMs: Math.max(300, Math.min(5000, Number(plan.waitMs ?? 1200))),
      reason: String(plan.reason ?? "").slice(0, 180),
    },
  };
}

// Per-deck chat history persistence (confined strictly inside decks state dir)
function getChatDir() {
  return join(getUserStateDir(), "decks");
}

async function resolveSafeChatPath(deckId) {
  const cleanId = assertValidDeckId(deckId);
  const dir = getChatDir();
  await mkdir(dir, { recursive: true });
  const realDir = await realpath(dir);
  const target = resolve(realDir, `${cleanId}.chat.json`);
  if (!target.startsWith(realDir + sep)) {
    throw new Error("Path traversal blocked.");
  }
  try {
    const st = await lstat(target);
    if (st.isSymbolicLink()) throw new Error("Symlink chat file is not allowed.");
  } catch (err) {
    if (err.code !== "ENOENT") throw err;
  }
  return target;
}

/** Chat messages can come from the browser or an older file, so their markup is checked again before use. */
export function normalizeChatMessages(messages) {
  return (Array.isArray(messages) ? messages : [])
    .filter((m) => m && typeof m === "object" && (m.role === "user" || m.role === "assistant"))
    .slice(-40)
    .map((m) => {
      const next = { ...m, content: String(m.content ?? "").slice(0, 20000) };
      const suggestion = m.elementSuggestion;
      if (suggestion && typeof suggestion === "object" && suggestion.svg !== undefined) {
        const { svg, ...rest } = suggestion;
        const clean = sanitizeSvg(svg);
        next.elementSuggestion = clean ? { ...rest, svg: clean } : rest;
      }
      return next;
    });
}

export async function loadDeckChatHistory(deckId) {
  try {
    const filePath = await resolveSafeChatPath(deckId);
    const raw = await readFile(filePath, "utf8");
    const parsed = JSON.parse(raw);
    return normalizeChatMessages(parsed?.messages);
  } catch {
    return [];
  }
}

export async function saveDeckChatHistory(deckId, messages) {
  const filePath = await resolveSafeChatPath(deckId);
  const safeMsgs = normalizeChatMessages(messages);
  const tmpPath = `${filePath}.${randomUUID()}.tmp`;
  await writeFile(tmpPath, JSON.stringify({ deckId, updatedAt: new Date().toISOString(), messages: safeMsgs }, null, 2), "utf8");
  await rename(tmpPath, filePath);
  return safeMsgs;
}

export async function clearDeckChatHistory(deckId) {
  try {
    const filePath = await resolveSafeChatPath(deckId);
    await unlink(filePath);
  } catch (err) {
    if (err.code !== "ENOENT") throw err;
  }
}
