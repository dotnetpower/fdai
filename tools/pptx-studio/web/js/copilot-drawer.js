/**
 * Conversational Copilot CLI Drawer:
 * - Multi-turn slide deck drafting with archetype recommendations & 1-click apply
 * - Instant & AI-powered top-3 layout recommender for the active slide
 * - Natural-language Chart / SVG Graphic / Browser Capture triggers
 * - Per-deck chat history persistence and AbortController cancellation
 */
import { api } from "./api.js";
import { getArchetypeInfo } from "./archetype-meta.js";
import {
  addCustomElementToActiveSlide,
  openCaptureInsertModal,
  openChartInsertModal,
  openSvgInsertModal,
} from "./insert-modals.js";
import { $, escapeHtml, plainTitle, showToast, state } from "./state.js";
import { pushUndoSnapshot } from "./undo.js";

const STARTER_PROMPTS = [
  "경영진 대상 FDAI 자율 클라우드 운영 도입 제안서 6장 초안과 각 장표별 추천 레이아웃을 만들어줘",
  "현재 슬라이드 내용을 분석해서 가장 어울리는 레이아웃 3개를 추천해줘",
  "분기별 장애 대응 시간(MTTR) 감소 추이를 선 차트로 만들어줘 (Q1 42분, Q2 24분, Q3 11분, Q4 5분)",
  "로컬 콘솔 거버넌스 규칙 화면을 캡처해서 현재 장표에 배치할 계획을 잡아줘",
];

let drawerEl = null;
let messages = [];
let activeAbort = null;
let cliStatus = { available: false, version: null };
let wiredCallbacks = null;

function ensureDrawer() {
  if (drawerEl) return drawerEl;
  const el = document.createElement("aside");
  el.id = "copilotDrawer";
  el.className = "copilot-drawer hidden";
  el.setAttribute("aria-label", "Copilot CLI 대화형 슬라이드 어시스턴트");

  el.innerHTML = `<div class="copilot-drawer-head">
      <div class="copilot-title-wrap">
        <span class="copilot-orb" aria-hidden="true">✦</span>
        <div>
          <div class="copilot-title">Copilot 슬라이드 아키텍트</div>
          <div class="copilot-status-line" id="copilotStatusLine">
            <span class="copilot-status-dot"></span><span>연결 확인 중...</span>
          </div>
        </div>
      </div>
      <div class="copilot-head-actions">
        <select class="copilot-model-select" id="copilotModelSelect" title="Copilot CLI 모델 선택">
          <option value="auto">Auto</option>
          <option value="claude-sonnet-4.5">Sonnet 4.5</option>
          <option value="gpt-5">GPT-5</option>
        </select>
        <button class="btn icon sm subtle" id="clearCopilotChatBtn" type="button" title="대화 초기화">↺</button>
        <button class="btn icon sm subtle" id="closeCopilotDrawerBtn" type="button" title="닫기">✕</button>
      </div>
    </div>

    <div class="copilot-messages" id="copilotMessages"></div>

    <div class="copilot-composer">
      <div class="copilot-composer-status hidden" id="copilotProgressBar">
        <span id="copilotProgressText">Copilot CLI 응답 생성 중...</span>
        <button class="btn sm danger" id="abortCopilotBtn" type="button">중단</button>
      </div>
      <div class="copilot-input-row">
        <textarea class="copilot-textarea" id="copilotInput" rows="2" placeholder="자연어로 장표 초안, 레이아웃 추천, 차트/그래픽/캡처를 요청하세요... (Enter 전송, Shift+Enter 줄바꿈)"></textarea>
        <button class="btn primary" id="sendCopilotBtn" type="button">전송</button>
      </div>
    </div>`;

  document.body.appendChild(el);
  drawerEl = el;

  $("closeCopilotDrawerBtn")?.addEventListener("click", closeCopilotDrawer);
  $("abortCopilotBtn")?.addEventListener("click", () => {
    activeAbort?.abort();
  });
  $("clearCopilotChatBtn")?.addEventListener("click", async () => {
    messages = [];
    if (state.activeDeckId) {
      await api.clearCopilotChat(state.activeDeckId).catch(() => {});
    }
    renderMessages();
    showToast("대화 기록을 초기화했습니다.");
  });
  $("sendCopilotBtn")?.addEventListener("click", () => submitUserInput());
  $("copilotInput")?.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      submitUserInput();
    }
  });

  return drawerEl;
}

export function isCopilotDrawerOpen() {
  return Boolean(drawerEl && !drawerEl.classList.contains("hidden"));
}

export function closeCopilotDrawer() {
  drawerEl?.classList.add("hidden");
}

export async function openCopilotDrawer(callbacks, { initialPrompt = "" } = {}) {
  wiredCallbacks = callbacks;
  const el = ensureDrawer();
  el.classList.remove("hidden");
  refreshCliStatus();

  if (state.activeDeckId) {
    try {
      const res = await api.loadCopilotChat(state.activeDeckId);
      messages = res.messages ?? [];
    } catch {
      messages = [];
    }
  }
  renderMessages();

  if (initialPrompt && $("copilotInput")) {
    $("copilotInput").value = initialPrompt;
    $("copilotInput").focus();
  } else {
    $("copilotInput")?.focus();
  }
}

async function refreshCliStatus() {
  try {
    cliStatus = await api.copilotStatus();
  } catch {
    cliStatus = { available: false, version: null };
  }
  const line = $("copilotStatusLine");
  if (!line) return;
  if (cliStatus.available) {
    line.innerHTML = `<span class="copilot-status-dot"></span><span>${escapeHtml(cliStatus.version || "Copilot CLI 연결됨")}</span>`;
  } else {
    line.innerHTML = `<span class="copilot-status-dot offline"></span><span>Copilot CLI 오프라인 (휴리스틱 추천 가능)</span>`;
  }
}

function setBusy(busy, statusText = "Copilot CLI 응답 생성 중...") {
  $("copilotProgressBar")?.classList.toggle("hidden", !busy);
  if ($("copilotProgressText")) $("copilotProgressText").textContent = statusText;
  if ($("sendCopilotBtn")) $("sendCopilotBtn").disabled = busy;
}

function applyOutlineToDeck(outline, deckTitle, mode = "replace") {
  if (!Array.isArray(outline) || outline.length === 0) return;
  const newSlides = outline.map((o) => structuredClone(o.slide));

  if (!state.ir || state.view !== "editor") {
    // Create a brand new deck from Home view!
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
  showToast(mode === "replace" ? `${newSlides.length}장 초안을 덱에 적용했습니다.` : `${newSlides.length}장을 현재 위치 뒤에 삽입했습니다.`);
}

export async function runQuickLayoutRecommendation(callbacks) {
  wiredCallbacks = callbacks;
  const slide = state.ir?.slides?.[state.activeSlideIndex];
  if (!slide) {
    showToast("추천할 슬라이드가 없습니다.");
    return;
  }
  await openCopilotDrawer(callbacks);
  setBusy(true, "현재 슬라이드에 가장 어울리는 레이아웃을 분석 중...");
  try {
    const res = await api.recommendLayout({
      slide,
      draftText: `${plainTitle(slide.title)} ${slide.subtitle ?? ""} ${slide.cardBody ?? ""}`,
      useAi: false,
    });
    messages.push({
      role: "assistant",
      content: `"${plainTitle(slide.title) || `슬라이드 ${state.activeSlideIndex + 1}`}"의 내용 구조를 분석해 상위 3개 추천 레이아웃을 선정했습니다.`,
      recommendations: res.recommendations ?? [],
      ts: new Date().toISOString(),
    });
    renderMessages();
  } catch (err) {
    showToast(`레이아웃 추천 실패: ${err.message}`);
  } finally {
    setBusy(false);
  }
}

function renderMessages() {
  const wrap = $("copilotMessages");
  if (!wrap) return;

  if (messages.length === 0) {
    wrap.innerHTML = `<div class="copilot-empty-state">
      <h3>자연어로 PPT 초안부터 차트·캡처까지</h3>
      <p>주제와 청중을 말씀해 주시면 로컬 Copilot CLI가 장표별 초안과 최적 아키타입을 추천하고, 차트·다이어그램·화면 캡처 요소까지 바로 만들어 드립니다.</p>
      <div class="copilot-starter-list">
        ${STARTER_PROMPTS.map(
          (p, i) => `<button class="copilot-starter-btn" type="button" data-starter-idx="${i}">${escapeHtml(p)}</button>`,
        ).join("")}
      </div>
    </div>`;
    wrap.querySelectorAll("[data-starter-idx]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const prompt = STARTER_PROMPTS[Number(btn.dataset.starterIdx)];
        if ($("copilotInput")) $("copilotInput").value = prompt;
        submitUserInput();
      });
    });
    return;
  }

  wrap.innerHTML = "";
  messages.forEach((msg, msgIdx) => {
    const box = document.createElement("div");
    box.className = `copilot-msg ${msg.role === "user" ? "user" : "assistant"}`;

    const textEl = document.createElement("div");
    textEl.className = "copilot-msg-text";
    textEl.textContent = msg.content || "";
    box.appendChild(textEl);

    // 1) Outline proposal cards
    if (Array.isArray(msg.outline) && msg.outline.length > 0) {
      const card = document.createElement("div");
      card.className = "copilot-proposal-card";
      card.innerHTML = `<div class="copilot-proposal-head">
          <span class="copilot-proposal-title">제안된 슬라이드 초안 (${msg.outline.length}장)</span>
          <span class="count-chip">${msg.copyPassed === false ? "Copy 검토 필요" : "Copy-Guard 통과"}</span>
        </div>
        <div class="copilot-outline-list">
          ${msg.outline
            .map((o, i) => {
              const info = getArchetypeInfo(o.archetype);
              return `<div class="copilot-outline-row">
                <span class="copilot-outline-num">${i + 1}</span>
                <div class="copilot-outline-body">
                  <div class="copilot-outline-top">
                    <span class="copilot-outline-title">${escapeHtml(o.slide?.title || `슬라이드 ${i + 1}`)}</span>
                    <span class="copilot-outline-arch">${escapeHtml(info.label)}</span>
                  </div>
                  <div class="copilot-outline-reason">${escapeHtml(o.reason || o.summary || "")}</div>
                </div>
              </div>`;
            })
            .join("")}
        </div>
        <div class="copilot-proposal-actions">
          <button class="btn primary sm" type="button" data-apply-outline="replace" data-msg-idx="${msgIdx}">
            ${state.view === "editor" ? "전체 덱에 적용" : "이 초안으로 새 덱 만들기"}
          </button>
          ${state.view === "editor" ? `<button class="btn sm" type="button" data-apply-outline="insert" data-msg-idx="${msgIdx}">현재 슬라이드 뒤에 삽입</button>` : ""}
        </div>`;

      card.querySelectorAll("[data-apply-outline]").forEach((btn) => {
        btn.addEventListener("click", () => {
          applyOutlineToDeck(msg.outline, msg.deckTitle, btn.dataset.applyOutline);
        });
      });
      box.appendChild(card);
    }

    // 2) Top-3 Layout recommendations
    if (Array.isArray(msg.recommendations) && msg.recommendations.length > 0) {
      const card = document.createElement("div");
      card.className = "copilot-proposal-card";
      card.innerHTML = `<div class="copilot-proposal-head">
          <span class="copilot-proposal-title">추천 레이아웃 상위 ${msg.recommendations.length}안</span>
        </div>
        <div class="copilot-outline-list">
          ${msg.recommendations
            .map((rec, i) => {
              const info = getArchetypeInfo(rec.archetype);
              return `<div class="copilot-outline-row">
                <span class="copilot-outline-num">${i + 1}</span>
                <div class="copilot-outline-body">
                  <div class="copilot-outline-top">
                    <span class="copilot-outline-title">${escapeHtml(info.label)}</span>
                    <span class="copilot-outline-arch">적합도 ${Math.round(rec.score ?? 85)}%</span>
                  </div>
                  <div class="copilot-outline-reason">${escapeHtml(rec.reason || info.desc)}</div>
                </div>
                <button class="btn sm subtle" type="button" data-apply-rec="${escapeHtml(rec.archetype)}">적용</button>
              </div>`;
            })
            .join("")}
        </div>`;

      card.querySelectorAll("[data-apply-rec]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const slide = state.ir?.slides?.[state.activeSlideIndex];
          if (!slide) return;
          pushUndoSnapshot();
          slide.archetype = btn.dataset.applyRec;
          wiredCallbacks?.onDeckMutated?.({ forceSync: true, rerenderStage: true });
          showToast(`레이아웃을 "${getArchetypeInfo(slide.archetype).label}"(으)로 전환했습니다.`);
        });
      });
      box.appendChild(card);
    }

    // 3) Element suggestion (Chart / SVG / Capture)
    if (msg.elementSuggestion) {
      const es = msg.elementSuggestion;
      const card = document.createElement("div");
      card.className = "copilot-proposal-card";
      if (es.kind === "chart" && es.svg) {
        card.innerHTML = `<div class="copilot-proposal-head">
            <span class="copilot-proposal-title">생성된 차트: ${escapeHtml(es.name || "차트")}</span>
          </div>
          <div class="copilot-svg-preview">${es.svg}</div>
          <div class="copilot-proposal-actions">
            <button class="btn primary sm" type="button" data-insert-es="chart">현재 슬라이드에 삽입</button>
          </div>`;
        card.querySelector("[data-insert-es]")?.addEventListener("click", () => {
          addCustomElementToActiveSlide(
            { kind: "chart", name: es.name || "AI 차트", spec: es.spec, x: 6.45, y: 1.75, w: 6.15, h: 4.55 },
            wiredCallbacks,
          );
        });
      } else if (es.kind === "capture" && es.plan) {
        card.innerHTML = `<div class="copilot-proposal-head">
            <span class="copilot-proposal-title">브라우저 캡처 제안</span>
          </div>
          <div class="copilot-outline-reason">대상 URL: ${escapeHtml(es.plan.url || "")}</div>
          <div class="copilot-proposal-actions">
            <button class="btn primary sm" type="button" data-insert-es="capture">캡처 모달에서 확인 후 실행</button>
          </div>`;
        card.querySelector("[data-insert-es]")?.addEventListener("click", () => {
          openCaptureInsertModal(wiredCallbacks, { initialUrl: es.plan.url || "" });
        });
      } else {
        card.innerHTML = `<div class="copilot-proposal-head">
            <span class="copilot-proposal-title">시각 요소 생성 바로가기</span>
          </div>
          <div class="copilot-proposal-actions">
            <button class="btn sm" type="button" data-open-es="chart">차트 생성기 열기</button>
            <button class="btn sm" type="button" data-open-es="svg">그래픽 생성기 열기</button>
            <button class="btn sm" type="button" data-open-es="capture">화면 캡처 열기</button>
          </div>`;
        card.querySelector('[data-open-es="chart"]')?.addEventListener("click", () =>
          openChartInsertModal(wiredCallbacks, { initialPrompt: es.prompt || "" }),
        );
        card.querySelector('[data-open-es="svg"]')?.addEventListener("click", () =>
          openSvgInsertModal(wiredCallbacks, { initialPrompt: es.prompt || "" }),
        );
        card.querySelector('[data-open-es="capture"]')?.addEventListener("click", () =>
          openCaptureInsertModal(wiredCallbacks, { initialPrompt: es.prompt || "" }),
        );
      }
      box.appendChild(card);
    }

    wrap.appendChild(box);
  });

  wrap.scrollTop = wrap.scrollHeight;
}

async function submitUserInput() {
  const input = $("copilotInput");
  const text = input?.value.trim();
  if (!text || activeAbort) return;

  input.value = "";
  messages.push({ role: "user", content: text, ts: new Date().toISOString() });
  renderMessages();

  activeAbort = new AbortController();
  setBusy(true, "Copilot CLI에 요청을 전송 중...");

  try {
    const assistantMsg = await api.streamCopilotChat(
      {
        deckId: state.activeDeckId || "",
        message: text,
        messages: messages.slice(0, -1),
        currentIr: state.ir,
        activeSlideIndex: state.activeSlideIndex,
        model: $("copilotModelSelect")?.value || "auto",
      },
      {
        signal: activeAbort.signal,
        onStatus: (s) => setBusy(true, s || "초안 구성 중..."),
        onDelta: () => setBusy(true, "Copilot CLI 응답 수신 중..."),
      },
    );

    if (assistantMsg) {
      messages.push(assistantMsg);
    }
    renderMessages();
  } catch (err) {
    messages.push({
      role: "assistant",
      content: `요청을 완료하지 못했습니다: ${err.message}`,
      ts: new Date().toISOString(),
    });
    renderMessages();
  } finally {
    activeAbort = null;
    setBusy(false);
  }
}
