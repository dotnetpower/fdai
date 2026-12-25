/**
 * Docked Right-Panel AI Copilot Workspace (with Home-view sheet fallback):
 * - Real-time 2-channel token streaming with blinking cursor, phase indicator, and elapsed timer
 * - Live active-slide context bar + 1-click quick actions (layout, copy, chart, speaker notes)
 * - Auto-growing composer with integrated Send / Stop toggle and retry recovery
 * - Per-deck chat history persistence and AbortController cancellation
 */
import { api } from "./api.js";
import { getArchetypeInfo } from "./archetype-meta.js";
import {
  buildDiffProposalCard,
  getActiveAiScope,
  renderAiScopeBar,
  tryDeterministicSlashCommand,
  wireSlashAndMentionMenu,
} from "./copilot-diff-pro.js";
import {
  buildElementSuggestionCard,
  buildOutlineCard,
  buildRecommendationsCard,
  renderMarkdownHtml,
} from "./copilot-render.js";
import {
  addCustomElementToActiveSlide,
  openCaptureInsertModal,
  openChartInsertModal,
  openSvgInsertModal,
} from "./insert-modals.js";
import { $, escapeHtml, plainTitle, showToast, state } from "./state.js";
import { pushUndoSnapshot } from "./undo.js";

const STARTER_PROMPTS = [
  "경영진 대상 FDAI 자율 클라우드 운영 도입 제안서 6장 초안과 장표별 추천 레이아웃을 만들어줘",
  "현재 슬라이드 내용을 분석해서 가장 어울리는 레이아웃 3개를 추천해줘",
  "분기별 장애 대응 시간(MTTR) 감소 추이를 선 차트로 만들어줘 (Q1 42분, Q2 24분, Q3 11분, Q4 5분)",
  "현재 슬라이드의 핵심 메시지를 임원 발표 톤으로 간결하게 다듬어줘",
];

let rootEl = null;
let homeModalEl = null;
let messages = [];
let loadedDeckId = null;
let activeAbort = null;
let cliStatus = { available: false, version: null };
let activeModelLabel = "";
let wiredCallbacks = null;
let elapsedTimer = null;

function ensureCopilotRoot() {
  if (rootEl) return rootEl;
  const el = document.createElement("div");
  el.id = "copilotRoot";
  el.className = "copilot-workspace";

  el.innerHTML = `<div class="copilot-head">
      <div class="copilot-head-meta">
        <span class="copilot-status-dot" id="copilotStatusDot"></span>
        <span class="copilot-status-text" id="copilotStatusText">연결 확인 중...</span>
        <span class="copilot-model-chip hidden" id="copilotActiveModelChip"></span>
      </div>
      <div class="copilot-head-actions">
        <select class="copilot-model-select" id="copilotModelSelect" aria-label="Copilot 모델 선택" title="모델 선택">
          <option value="auto">Auto</option>
          <option value="claude-sonnet-4.5">Sonnet 4.5</option>
          <option value="gpt-5">GPT-5</option>
        </select>
        <button class="btn icon sm subtle" id="clearCopilotChatBtn" type="button" title="대화 초기화">↺</button>
      </div>
    </div>

    <div class="copilot-context-bar hidden" id="copilotContextBar">
      <div class="copilot-context-slide" id="copilotContextSlide"></div>
      <div id="copilotScopeHost"></div>
      <div class="copilot-quick-chips">
        <button class="copilot-chip" type="button" data-ai-quick="layout">레이아웃 추천</button>
        <button class="copilot-chip" type="button" data-ai-quick="copy">카피 다듬기</button>
        <button class="copilot-chip" type="button" data-ai-quick="chart">차트 제안</button>
        <button class="copilot-chip" type="button" data-ai-quick="notes">발표 노트</button>
      </div>
    </div>

    <div class="copilot-messages" id="copilotMessages" aria-live="polite"></div>

    <div class="copilot-composer">
      <div class="copilot-input-shell">
        <textarea class="copilot-textarea" id="copilotInput" rows="1" placeholder="장표 초안, 레이아웃, 차트·캡처를 자연어로 요청..."></textarea>
        <button class="copilot-send-btn" id="sendCopilotBtn" type="button" title="전송 (Enter)" aria-label="전송">
          <svg class="icon-send" width="15" height="15" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
            <path d="M8 13V3.5M4 7.5 8 3.5l4 4" stroke-linecap="round" stroke-linejoin="round"/>
          </svg>
          <svg class="icon-stop hidden" width="13" height="13" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true">
            <rect x="3.5" y="3.5" width="9" height="9" rx="2"/>
          </svg>
        </button>
      </div>
      <div class="copilot-composer-hint">
        <span>Enter 전송 · Shift+Enter 줄바꿈</span>
        <span id="copilotStreamHint"></span>
      </div>
    </div>`;

  rootEl = el;
  wireCopilotRootEvents(el);
  return rootEl;
}

function wireCopilotRootEvents(el) {
  const input = el.querySelector("#copilotInput");
  const sendBtn = el.querySelector("#sendCopilotBtn");

  const autoResize = () => {
    if (!input) return;
    input.style.height = "auto";
    input.style.height = `${Math.min(116, Math.max(36, input.scrollHeight))}px`;
  };
  input?.addEventListener("input", autoResize);
  wireSlashAndMentionMenu(el.querySelector(".copilot-composer"), input);

  sendBtn?.addEventListener("click", () => {
    if (activeAbort) {
      activeAbort.abort();
    } else {
      submitUserInput();
    }
  });

  input?.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      if (!activeAbort) submitUserInput();
    }
  });

  el.querySelector("#clearCopilotChatBtn")?.addEventListener("click", async () => {
    if (activeAbort) activeAbort.abort();
    messages = [];
    if (state.activeDeckId) {
      await api.clearCopilotChat(state.activeDeckId).catch(() => {});
    }
    renderMessages();
    showToast("AI 대화 기록을 초기화했습니다.");
  });

  el.querySelectorAll("[data-ai-quick]").forEach((chip) => {
    chip.addEventListener("click", () => {
      const action = chip.dataset.aiQuick;
      const slide = state.ir?.slides?.[state.activeSlideIndex];
      const slideNo = state.activeSlideIndex + 1;
      const slideTitle = plainTitle(slide?.title) || `슬라이드 ${slideNo}`;

      if (action === "layout") {
        runQuickLayoutRecommendation(wiredCallbacks);
        return;
      }
      if (action === "copy") {
        submitUserInput(
          cliStatus.available
            ? `현재 ${slideNo}번 슬라이드("${slideTitle}")의 헤드라인과 본문을 임원 발표 톤(Copy-Guard 준수)에 맞게 더 간결하고 힘 있게 다듬어줘.`
            : "/copy",
        );
      } else if (action === "chart") {
        submitUserInput(
          cliStatus.available
            ? `현재 ${slideNo}번 슬라이드("${slideTitle}")의 내용을 뒷받침할 핵심 데이터 차트 1개를 제안하고 바로 삽입할 수 있게 만들어줘.`
            : "/chart",
        );
      } else if (action === "notes") {
        submitUserInput(
          cliStatus.available
            ? `현재 ${slideNo}번 슬라이드("${slideTitle}")에 어울리는 30초 분량의 자연스러운 한국어 발표자 스크립트를 작성해줘.`
            : "/notes",
        );
      }
    });
  });
}

function ensureHomeAiModal() {
  if (homeModalEl) return homeModalEl;
  const backdrop = document.createElement("div");
  backdrop.id = "homeAiModal";
  backdrop.className = "modal-backdrop hidden";
  backdrop.setAttribute("role", "dialog");
  backdrop.setAttribute("aria-modal", "true");
  backdrop.setAttribute("aria-label", "AI 코파일럿 초안 작성");
  backdrop.innerHTML = `<div class="modal-card modal-card-ai-home">
      <div class="modal-head">
        <div class="ai-modal-title">
          <svg width="15" height="15" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" aria-hidden="true">
            <path d="M8 1.5 9.6 6.4 14.5 8 9.6 9.6 8 14.5 6.4 9.6 1.5 8 6.4 6.4Z" stroke-linejoin="round"/>
          </svg>
          <h2>AI 초안 어시스턴트</h2>
        </div>
        <button class="btn icon sm" id="closeHomeAiModalBtn" type="button" aria-label="닫기">✕</button>
      </div>
      <div class="home-ai-host" id="homeAiModalHost"></div>
    </div>`;
  document.body.appendChild(backdrop);

  backdrop.querySelector("#closeHomeAiModalBtn")?.addEventListener("click", closeCopilotDrawer);
  backdrop.addEventListener("click", (e) => {
    if (e.target === backdrop) closeCopilotDrawer();
  });
  homeModalEl = backdrop;
  return homeModalEl;
}

function attachToHost(hostEl) {
  const root = ensureCopilotRoot();
  if (hostEl && root.parentElement !== hostEl) {
    hostEl.appendChild(root);
  }
}

export function mountDockedCopilot(callbacks) {
  wiredCallbacks = callbacks;
  attachToHost($("insp-ai"));
  syncCopilotContext();
  refreshCliStatus();
  renderMessages();
}

export function syncCopilotContext() {
  const bar = $("copilotContextBar");
  const label = $("copilotContextSlide");
  if (!bar || !label) return;
  const inEditor = state.view === "editor" && Boolean(state.ir?.slides?.length);
  bar.classList.toggle("hidden", !inEditor);
  if (inEditor) {
    const slide = state.ir.slides[state.activeSlideIndex];
    const title = plainTitle(slide?.title) || "제목 없는 슬라이드";
    const info = getArchetypeInfo(slide?.archetype);
    label.innerHTML = `<span class="ctx-slide-num">#${escapeHtml(state.activeSlideIndex + 1)}</span>
      <span class="ctx-slide-title">${escapeHtml(title)}</span>
      <span class="ctx-slide-arch">${escapeHtml(info.label)}</span>`;
    renderAiScopeBar($("copilotScopeHost"));
  }
}

export async function loadActiveDeckCopilotChat({ force = false } = {}) {
  const deckId = state.view === "editor" ? (state.activeDeckId || "") : "";
  if (!force && deckId === loadedDeckId) return;
  loadedDeckId = deckId;
  if (!deckId) {
    messages = [];
    renderMessages();
    return;
  }
  try {
    const res = await api.loadCopilotChat(deckId);
    messages = res.messages ?? [];
  } catch {
    messages = [];
  }
  renderMessages();
}

export function isCopilotDrawerOpen() {
  const inHomeModal = Boolean(homeModalEl && !homeModalEl.classList.contains("hidden"));
  const inAiTab = Boolean($("insp-ai")?.classList.contains("active") && !state.rightCollapsed && state.view === "editor");
  return inHomeModal || inAiTab;
}

export function closeCopilotDrawer() {
  if (homeModalEl && !homeModalEl.classList.contains("hidden")) {
    homeModalEl.classList.add("hidden");
    attachToHost($("insp-ai"));
  }
}

export async function openCopilotDrawer(callbacks, { initialPrompt = "", autoSend = false } = {}) {
  wiredCallbacks = callbacks;
  refreshCliStatus();

  if (state.view === "editor") {
    closeCopilotDrawer();
    attachToHost($("insp-ai"));
    wiredCallbacks?.onActivateAiTab?.();
    await loadActiveDeckCopilotChat();
    syncCopilotContext();
  } else {
    const modal = ensureHomeAiModal();
    attachToHost(modal.querySelector("#homeAiModalHost"));
    modal.classList.remove("hidden");
    syncCopilotContext();
    renderMessages();
  }

  const input = $("copilotInput");
  if (initialPrompt && input) {
    input.value = initialPrompt;
    input.dispatchEvent(new Event("input"));
    if (autoSend) {
      submitUserInput();
      return;
    }
  }
  input?.focus();
}

async function refreshCliStatus() {
  try {
    cliStatus = await api.copilotStatus();
  } catch {
    cliStatus = { available: false, version: null };
  }
  const dot = $("copilotStatusDot");
  const text = $("copilotStatusText");
  if (!dot || !text) return;
  if (cliStatus.available) {
    dot.classList.remove("offline");
    text.textContent = cliStatus.version
      ? cliStatus.version.replace(/^GitHub\s+/i, "").replace(/\.+$/, "")
      : "Copilot CLI 연결됨";
  } else {
    dot.classList.add("offline");
    text.textContent = "CLI 오프라인 (휴리스틱 가능)";
  }
  updateModelChip(activeModelLabel);
}

function updateModelChip(model) {
  if (model) activeModelLabel = model;
  const chip = $("copilotActiveModelChip");
  if (!chip) return;
  if (activeModelLabel) {
    chip.textContent = activeModelLabel;
    chip.classList.remove("hidden");
  } else {
    chip.classList.add("hidden");
  }
}

function setComposerStreaming(streaming, hintText = "") {
  const sendBtn = $("sendCopilotBtn");
  const hint = $("copilotStreamHint");
  if (sendBtn) {
    sendBtn.classList.toggle("is-stop", streaming);
    sendBtn.title = streaming ? "응답 생성 중단" : "전송 (Enter)";
    sendBtn.setAttribute("aria-label", streaming ? "중단" : "전송");
    sendBtn.querySelector(".icon-send")?.classList.toggle("hidden", streaming);
    sendBtn.querySelector(".icon-stop")?.classList.toggle("hidden", !streaming);
  }
  if (hint) hint.textContent = hintText;
}

function applyOutlineToDeck(outline, deckTitle, mode = "replace") {
  if (!Array.isArray(outline) || outline.length === 0) return;
  const newSlides = outline.map((o) => structuredClone(o.slide));

  if (!state.ir || state.view !== "editor") {
    api
      .createDeck({
        title: deckTitle || "AI 초안 프레젠테이션",
        theme: "copilot-luminous",
        ir: {
          meta: { title: deckTitle || "AI 초안 프레젠테이션", audience: "executive" },
          theme: "copilot-luminous",
          slides: newSlides,
        },
      })
      .then((res) => {
        closeCopilotDrawer();
        showToast(`"${res.deck.ir.meta.title}" 새 덱을 생성했습니다.`);
        wiredCallbacks?.onOpenDeck?.(res.deck.id);
      })
      .catch((err) => showToast(`덱 생성 실패: ${err.message}`));
    return;
  }

  pushUndoSnapshot();
  if (mode === "replace") {
    state.ir.slides = newSlides;
    if (deckTitle && state.ir.meta) state.ir.meta.title = deckTitle;
    if ($("deckTitleInput") && deckTitle) $("deckTitleInput").value = deckTitle;
    state.activeSlideIndex = 0;
  } else {
    const insertAt = Math.min(state.activeSlideIndex + 1, state.ir.slides.length);
    state.ir.slides.splice(insertAt, 0, ...newSlides);
    state.activeSlideIndex = insertAt;
  }
  state.parsedSlideElements = [];
  state.selectedElement = null;
  wiredCallbacks?.onDeckMutated?.({ forceSync: true, rerenderStage: true });
  showToast(
    mode === "replace"
      ? `${newSlides.length}장 초안을 덱에 적용했습니다.`
      : `${newSlides.length}장을 현재 슬라이드 뒤에 삽입했습니다.`,
  );
}

export async function runQuickLayoutRecommendation(callbacks, { useAi = false } = {}) {
  wiredCallbacks = callbacks;
  const slide = state.ir?.slides?.[state.activeSlideIndex];
  if (!slide) {
    showToast("추천할 슬라이드가 없습니다.");
    return;
  }
  await openCopilotDrawer(callbacks);
  const title = plainTitle(slide.title) || `슬라이드 ${state.activeSlideIndex + 1}`;
  setComposerStreaming(true, useAi ? "AI 심층 레이아웃 분석 중..." : "레이아웃 구조 분석 중...");
  try {
    const res = await api.recommendLayout({
      slide,
      draftText: `${title} ${slide.subtitle ?? ""} ${slide.cardBody ?? ""}`,
      useAi,
      model: $("copilotModelSelect")?.value || "auto",
    });
    messages.push({
      role: "assistant",
      content: `"${title}"의 내용 구조를 분석해 가장 적합한 **상위 3개 레이아웃**을 선정했습니다.`,
      recommendations: res.recommendations ?? [],
      recSource: res.source ?? (useAi ? "copilot" : "heuristic"),
      ts: new Date().toISOString(),
    });
    renderMessages();
  } catch (err) {
    showToast(`레이아웃 추천 실패: ${err.message}`);
  } finally {
    setComposerStreaming(false);
  }
}

function getCardHandlers() {
  return {
    onApplyOutline: (outline, deckTitle, mode) => applyOutlineToDeck(outline, deckTitle, mode),
    onApplyArchetype: (arch) => {
      const slide = state.ir?.slides?.[state.activeSlideIndex];
      if (!slide) return;
      pushUndoSnapshot();
      slide.archetype = arch;
      wiredCallbacks?.onDeckMutated?.({ forceSync: true, rerenderStage: true });
      showToast(`레이아웃을 "${getArchetypeInfo(slide.archetype).label}"(으)로 전환했습니다.`);
    },
    onRequestAiLayout: () => runQuickLayoutRecommendation(wiredCallbacks, { useAi: true }),
    onInsertChart: (es) =>
      addCustomElementToActiveSlide(
        { kind: "chart", name: es.name || "AI 차트", spec: es.spec, x: 6.45, y: 1.9, w: 6.15, h: 3.46 },
        wiredCallbacks,
      ),
    onInsertSvg: (es) =>
      addCustomElementToActiveSlide(
        { kind: "svg", name: es.name || "AI 벡터 그래픽", svg: es.svg, x: 6.45, y: 1.9, w: 6.15, h: 3.46 },
        wiredCallbacks,
      ),
    onOpenModal: (kind, promptOrUrl) => {
      if (kind === "chart") openChartInsertModal(wiredCallbacks, { initialPrompt: promptOrUrl });
      else if (kind === "svg") openSvgInsertModal(wiredCallbacks, { initialPrompt: promptOrUrl });
      else openCaptureInsertModal(wiredCallbacks, { initialUrl: promptOrUrl.startsWith("http") ? promptOrUrl : "", initialPrompt: promptOrUrl.startsWith("http") ? "" : promptOrUrl });
    },
  };
}

function isNearBottom(el) {
  return el.scrollHeight - el.scrollTop - el.clientHeight < 64;
}

function renderMessages() {
  const wrap = $("copilotMessages");
  if (!wrap) return;

  if (messages.length === 0) {
    wrap.innerHTML = `<div class="copilot-empty-state">
      <div class="copilot-empty-badge">
        <svg width="15" height="15" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" aria-hidden="true">
          <path d="M8 1.5 9.6 6.4 14.5 8 9.6 9.6 8 14.5 6.4 9.6 1.5 8 6.4 6.4Z" stroke-linejoin="round"/>
        </svg>
      </div>
      <h3>자연어로 장표 초안부터 차트·캡처까지</h3>
      <p>주제와 청중을 말씀해 주시면 로컬 Copilot CLI가 실시간으로 답변하며 아키타입, 초안, 시각화 요소를 제안합니다.</p>
      <div class="copilot-starter-list">
        ${STARTER_PROMPTS.map(
          (p, i) => `<button class="copilot-starter-btn" type="button" data-starter-idx="${i}">${escapeHtml(p)}</button>`,
        ).join("")}
      </div>
    </div>`;
    wrap.querySelectorAll("[data-starter-idx]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const prompt = STARTER_PROMPTS[Number(btn.dataset.starterIdx)];
        submitUserInput(prompt);
      });
    });
    return;
  }

  const handlers = getCardHandlers();
  wrap.innerHTML = "";

  messages.forEach((msg) => {
    const box = document.createElement("div");
    box.className = `copilot-msg ${msg.role === "user" ? "user" : "assistant"}${msg.isError ? " is-error" : ""}`;

    const textEl = document.createElement("div");
    textEl.className = "copilot-msg-text";
    if (msg.role === "user") {
      textEl.textContent = msg.content || "";
    } else {
      // fdai-ignore: fdai-ql/embedded-malicious-code reason=renderMarkdownHtml escapes the answer before it adds markup
      textEl.innerHTML = renderMarkdownHtml(msg.content || "");
    }
    box.appendChild(textEl);

    if (Array.isArray(msg.outline) && msg.outline.length > 0) {
      box.appendChild(buildOutlineCard(msg, handlers));
    }
    if (Array.isArray(msg.recommendations) && msg.recommendations.length > 0) {
      box.appendChild(buildRecommendationsCard(msg, handlers));
    }
    if (msg.elementSuggestion) {
      box.appendChild(buildElementSuggestionCard(msg.elementSuggestion, handlers));
    }
    if (msg.diffProposal) {
      box.appendChild(buildDiffProposalCard(msg.diffProposal, wiredCallbacks));
    }

    if (msg.role === "assistant") {
      const foot = document.createElement("div");
      foot.className = "copilot-msg-foot";
      if (msg.model) {
        const mTag = document.createElement("span");
        mTag.className = "copilot-msg-meta";
        mTag.textContent = msg.model;
        foot.appendChild(mTag);
      }
      if (msg.content && !msg.isError) {
        const copyBtn = document.createElement("button");
        copyBtn.className = "copilot-msg-action";
        copyBtn.type = "button";
        copyBtn.textContent = "복사";
        copyBtn.addEventListener("click", async () => {
          await navigator.clipboard.writeText(msg.content).catch(() => {});
          showToast("응답 텍스트를 복사했습니다.");
        });
        foot.appendChild(copyBtn);
      }
      if (msg.retryPrompt) {
        const retryBtn = document.createElement("button");
        retryBtn.className = "copilot-msg-action is-retry";
        retryBtn.type = "button";
        retryBtn.textContent = "↻ 다시 시도";
        retryBtn.addEventListener("click", () => {
          // Remove failed error bubble and retry cleanly without duplicating user bubble
          const idx = messages.indexOf(msg);
          if (idx >= 0) messages.splice(idx, 1);
          submitUserInput(msg.retryPrompt, { skipPushUser: true });
        });
        foot.appendChild(retryBtn);
      }
      if (foot.childElementCount > 0) box.appendChild(foot);
    }

    wrap.appendChild(box);
  });

  wrap.scrollTop = wrap.scrollHeight;
}

function createLiveStreamingBubble() {
  const wrap = $("copilotMessages");
  if (!wrap) return null;

  const box = document.createElement("div");
  box.className = "copilot-msg assistant is-streaming";
  box.innerHTML = `<div class="copilot-stream-phase" id="copilotLivePhase">
      <span class="stream-dots" aria-hidden="true"><i></i><i></i><i></i></span>
      <span class="stream-phase-label" id="copilotLivePhaseText">Copilot CLI 연결 중...</span>
      <span class="stream-timer" id="copilotLiveTimer">0.0s</span>
    </div>
    <div class="copilot-msg-text hidden" id="copilotLiveText"></div>
    <div class="copilot-structuring-pill hidden" id="copilotLiveStructuring">
      <span class="stream-dots" aria-hidden="true"><i></i><i></i><i></i></span>
      <span id="copilotLiveStructuringText">슬라이드 초안·레이아웃 카드를 조립하는 중...</span>
    </div>`;

  wrap.appendChild(box);
  wrap.scrollTop = wrap.scrollHeight;

  const startedAt = performance.now();
  clearInterval(elapsedTimer);
  elapsedTimer = setInterval(() => {
    const t = box.querySelector("#copilotLiveTimer");
    if (t) t.textContent = `${((performance.now() - startedAt) / 1000).toFixed(1)}s`;
  }, 150);

  let streamedText = "";
  let rafId = null;

  const flushRender = () => {
    rafId = null;
    const textEl = box.querySelector("#copilotLiveText");
    if (!textEl || !streamedText) return;
    const stick = isNearBottom(wrap);
    textEl.classList.remove("hidden");
    const html = renderMarkdownHtml(streamedText);
    const cursor = '<span class="stream-cursor" aria-hidden="true"></span>';
    textEl.innerHTML = /(<\/(?:p|li|div)>)(?!.*<\/(?:p|li|div)>)/.test(html)
      ? html.replace(/(<\/(?:p|li|div)>)(?!.*<\/(?:p|li|div)>)/, `${cursor}$1`)
      : `${html}${cursor}`;
    if (stick) wrap.scrollTop = wrap.scrollHeight;
  };

  return {
    setStatus(msg) {
      const label = box.querySelector("#copilotLivePhaseText");
      if (label && msg) label.textContent = msg;
    },
    appendDelta(chunk) {
      if (!chunk) return;
      if (!streamedText) {
        box.querySelector("#copilotLivePhase")?.classList.add("is-compact");
        const label = box.querySelector("#copilotLivePhaseText");
        if (label) label.textContent = "응답 스트리밍 중";
      }
      streamedText += chunk;
      if (!rafId) rafId = requestAnimationFrame(flushRender);
    },
    setStructuring(msg) {
      if (rafId) {
        cancelAnimationFrame(rafId);
        flushRender();
      }
      const textEl = box.querySelector("#copilotLiveText");
      textEl?.querySelector(".stream-cursor")?.remove();
      const pill = box.querySelector("#copilotLiveStructuring");
      const pillText = box.querySelector("#copilotLiveStructuringText");
      if (pillText && msg) pillText.textContent = msg;
      pill?.classList.remove("hidden");
      if (isNearBottom(wrap)) wrap.scrollTop = wrap.scrollHeight;
    },
    getStreamedText() {
      return streamedText;
    },
    cleanup() {
      clearInterval(elapsedTimer);
      elapsedTimer = null;
      if (rafId) cancelAnimationFrame(rafId);
      box.remove();
    },
  };
}

async function submitUserInput(overridePrompt = null, { skipPushUser = false } = {}) {
  const input = $("copilotInput");
  const text = (overridePrompt !== null ? String(overridePrompt) : (input?.value ?? "")).trim();
  if (!text || activeAbort) return;

  if (input && overridePrompt === null) {
    input.value = "";
    input.style.height = "auto";
  }

  if (!skipPushUser) {
    messages.push({ role: "user", content: text, ts: new Date().toISOString() });
  }
  renderMessages();

  // Handle /layout via local heuristic/AI recommender or deterministic offline slash commands
  if (text.trim().toLowerCase() === "/layout") {
    runQuickLayoutRecommendation(wiredCallbacks, { useAi: false });
    return;
  }
  const deterministicReply = tryDeterministicSlashCommand(text, wiredCallbacks);
  if (deterministicReply) {
    messages.push(deterministicReply);
    renderMessages();
    return;
  }

  const aiScope = getActiveAiScope();
  const scopedMessage =
    aiScope.mode === "element" && aiScope.element
      ? `[선택 요소 범위: ${aiScope.element.name} (${aiScope.element.kind}, field=${aiScope.element.irField})]\n${text}`
      : text;

  activeAbort = new AbortController();
  setComposerStreaming(true, "응답 생성 중...");
  const liveBubble = createLiveStreamingBubble();

  try {
    const historyForServer = skipPushUser ? messages.slice(0, -1) : messages.slice(0, -1);
    const assistantMsg = await api.streamCopilotChat(
      {
        deckId: state.view === "editor" ? (state.activeDeckId || "") : "",
        message: scopedMessage,
        messages: historyForServer,
        currentIr: state.view === "editor" ? state.ir : null,
        activeSlideIndex: state.activeSlideIndex,
        model: $("copilotModelSelect")?.value || "auto",
      },
      {
        signal: activeAbort.signal,
        onMeta: (meta) => {
          if (meta?.model) updateModelChip(meta.model);
        },
        onStatus: (s) => {
          liveBubble?.setStatus(s);
          setComposerStreaming(true, s || "응답 생성 중...");
        },
        onDelta: (delta) => {
          liveBubble?.appendDelta(delta);
        },
        onPhase: (phase) => {
          if (phase?.phase === "structuring") {
            liveBubble?.setStructuring(phase.message);
            setComposerStreaming(true, phase.message || "구조화 중...");
          }
        },
      },
    );

    liveBubble?.cleanup();
    if (assistantMsg) {
      if (assistantMsg.model) updateModelChip(assistantMsg.model);
      messages.push(assistantMsg);
    }
    renderMessages();
  } catch (err) {
    const partial = liveBubble?.getStreamedText?.() || "";
    liveBubble?.cleanup();
    const isAbort = err?.name === "AbortError" || /취소/.test(err?.message ?? "");
    messages.push({
      role: "assistant",
      content: isAbort
        ? (partial ? `${partial}\n\n*(응답 생성이 중단되었습니다.)*` : "응답 생성을 중단했습니다.")
        : `요청을 완료하지 못했습니다: ${err.message}`,
      isError: !isAbort,
      retryPrompt: text,
      ts: new Date().toISOString(),
    });
    renderMessages();
  } finally {
    activeAbort = null;
    setComposerStreaming(false);
  }
}

