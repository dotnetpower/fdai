/**
 * Natural-language & interactive Insert Modals for Charts, Vector SVG Graphics/Diagrams,
 * Browser Screen Captures (Playwright), and Callout/Badge Overlays.
 */
import { api } from "./api.js";
import { $, escapeHtml, showToast, state } from "./state.js";
import { pushUndoSnapshot } from "./undo.js";

const PLACEMENT_PRESETS = {
  right: { label: "우측 강조 (16:9)", x: 6.45, y: 2.0, w: 6.15, h: 3.46 },
  center: { label: "중앙 와이드 (16:9)", x: 1.86, y: 1.38, w: 9.6, h: 5.4 },
  full: { label: "와이드 전체 (16:9)", x: 0.72, y: 0.92, w: 11.88, h: 6.18 },
  left: { label: "좌측 배치 (16:9)", x: 0.72, y: 2.0, w: 6.15, h: 3.46 },
};

const SVG_TEMPLATES = {
  process3: {
    label: "3단계 프로세스",
    name: "3단계 실행 프로세스",
    svg: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 960 540"><rect width="960" height="540" rx="20" fill="#F8FAFC" stroke="#E2E8F0" stroke-width="2"/><text x="48" y="64" font-family="Segoe UI, Pretendard, sans-serif" font-size="24" font-weight="700" fill="#0F172A">실시간 자율 운영 3단계 흐름</text><rect x="48" y="128" width="256" height="320" rx="16" fill="#FFFFFF" stroke="#CBD5E1" stroke-width="1.5"/><circle cx="96" cy="182" r="24" fill="#EFF6FF"/><text x="96" y="189" text-anchor="middle" font-family="Segoe UI, sans-serif" font-size="18" font-weight="800" fill="#0F62FE">01</text><text x="72" y="248" font-family="Segoe UI, Pretendard, sans-serif" font-size="20" font-weight="700" fill="#0F172A">실시간 감지</text><text x="72" y="286" font-family="Segoe UI, Pretendard, sans-serif" font-size="14" fill="#475569">리소스 상태 변경과</text><text x="72" y="308" font-family="Segoe UI, Pretendard, sans-serif" font-size="14" fill="#475569">보안 위험 신호를 즉시 포착</text><path d="M316 288h28m-8-8l8 8-8 8" stroke="#0F62FE" stroke-width="3" fill="none" stroke-linecap="round"/><rect x="352" y="128" width="256" height="320" rx="16" fill="#FFFFFF" stroke="#CBD5E1" stroke-width="1.5"/><circle cx="400" cy="182" r="24" fill="#ECFEFF"/><text x="400" y="189" text-anchor="middle" font-family="Segoe UI, sans-serif" font-size="18" font-weight="800" fill="#0284C7">02</text><text x="376" y="248" font-family="Segoe UI, Pretendard, sans-serif" font-size="20" font-weight="700" fill="#0F172A">온톨로지 분석</text><text x="376" y="286" font-family="Segoe UI, Pretendard, sans-serif" font-size="14" fill="#475569">의존성 영향 범위와</text><text x="376" y="308" font-family="Segoe UI, Pretendard, sans-serif" font-size="14" fill="#475569">근거 체인을 결정론적 검증</text><path d="M620 288h28m-8-8l8 8-8 8" stroke="#10B981" stroke-width="3" fill="none" stroke-linecap="round"/><rect x="656" y="128" width="256" height="320" rx="16" fill="#0F172A"/><circle cx="704" cy="182" r="24" fill="#1E293B"/><text x="704" y="189" text-anchor="middle" font-family="Segoe UI, sans-serif" font-size="18" font-weight="800" fill="#34D399">03</text><text x="680" y="248" font-family="Segoe UI, Pretendard, sans-serif" font-size="20" font-weight="700" fill="#F8FAFC">안전한 조치·검증</text><text x="680" y="286" font-family="Segoe UI, Pretendard, sans-serif" font-size="14" fill="#CBD5E1">승인 게이트와 Dry-Run 후</text><text x="680" y="308" font-family="Segoe UI, Pretendard, sans-serif" font-size="14" fill="#CBD5E1">독립 관측으로 결과 확정</text></svg>`,
  },
  layers3: {
    label: "3계층 아키텍처",
    name: "3계층 시스템 아키텍처",
    svg: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 960 540"><rect width="960" height="540" rx="20" fill="#0F172A"/><text x="48" y="60" font-family="Segoe UI, Pretendard, sans-serif" font-size="22" font-weight="700" fill="#F8FAFC">3계층 제어 아키텍처</text><rect x="48" y="96" width="864" height="114" rx="14" fill="#1E293B" stroke="#38BDF8" stroke-opacity="0.45"/><text x="76" y="138" font-family="Segoe UI, Pretendard, sans-serif" font-size="16" font-weight="700" fill="#38BDF8">Experience &amp; Governance Layer</text><text x="76" y="170" font-family="Segoe UI, Pretendard, sans-serif" font-size="13.5" fill="#CBD5E1">운영 콘솔 · 승인 워크플로 · 감사 증적 리포팅</text><rect x="48" y="232" width="864" height="114" rx="14" fill="#1E293B" stroke="#34D399" stroke-opacity="0.45"/><text x="76" y="274" font-family="Segoe UI, Pretendard, sans-serif" font-size="16" font-weight="700" fill="#34D399">Deterministic Control &amp; Ontology Core</text><text x="76" y="306" font-family="Segoe UI, Pretendard, sans-serif" font-size="13.5" fill="#CBD5E1">T0/T1 정책 엔진 · 리소스 관계 그래프 · 7대 안전 가드</text><rect x="48" y="368" width="864" height="114" rx="14" fill="#1E293B" stroke="#818CF8" stroke-opacity="0.45"/><text x="76" y="410" font-family="Segoe UI, Pretendard, sans-serif" font-size="16" font-weight="700" fill="#A5B4FC">Multi-Subscription Cloud Telemetry</text><text x="76" y="442" font-family="Segoe UI, Pretendard, sans-serif" font-size="13.5" fill="#CBD5E1">50+ Azure 구독 이벤트 · 변경 이력 · 보안 취약점 실시간 수집</text></svg>`,
  },
  compare2: {
    label: "전·후 비교 다이어그램",
    name: "Before / After 운영 비교",
    svg: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 960 540"><rect width="960" height="540" rx="20" fill="#FFFFFF" stroke="#E2E8F0" stroke-width="2"/><rect x="42" y="48" width="412" height="444" rx="16" fill="#F8FAFC" stroke="#CBD5E1"/><text x="74" y="102" font-family="Segoe UI, Pretendard, sans-serif" font-size="14" font-weight="700" fill="#64748B">BEFORE</text><text x="74" y="138" font-family="Segoe UI, Pretendard, sans-serif" font-size="22" font-weight="800" fill="#0F172A">수동·사후 장애 대응</text><text x="74" y="198" font-family="Segoe UI, Pretendard, sans-serif" font-size="15" fill="#475569">• 장애 발생 후 알람 폭주 확인</text><text x="74" y="242" font-family="Segoe UI, Pretendard, sans-serif" font-size="15" fill="#475569">• 구독별 개별 콘솔 수동 조회</text><text x="74" y="286" font-family="Segoe UI, Pretendard, sans-serif" font-size="15" fill="#475569">• 원인 파악까지 수 시간 소요</text><rect x="506" y="48" width="412" height="444" rx="16" fill="#0F172A"/><text x="538" y="102" font-family="Segoe UI, Pretendard, sans-serif" font-size="14" font-weight="700" fill="#34D399">AFTER</text><text x="538" y="138" font-family="Segoe UI, Pretendard, sans-serif" font-size="22" font-weight="800" fill="#F8FAFC">실시간 자율 감지·예방</text><text x="538" y="198" font-family="Segoe UI, Pretendard, sans-serif" font-size="15" fill="#E2E8F0">• 변경 즉시 영향 반경 자동 추적</text><text x="538" y="242" font-family="Segoe UI, Pretendard, sans-serif" font-size="15" fill="#E2E8F0">• 50+ 구독 통합 온톨로지 뷰</text><text x="538" y="286" font-family="Segoe UI, Pretendard, sans-serif" font-size="15" fill="#E2E8F0">• 승인 기반 즉시 복구 및 검증</text></svg>`,
  },
};

export function addCustomElementToActiveSlide(element, callbacks) {
  const slide = state.ir?.slides?.[state.activeSlideIndex];
  if (!slide) {
    showToast("먼저 편집할 슬라이드를 선택하세요.");
    return false;
  }
  pushUndoSnapshot();
  if (!Array.isArray(slide.customElements)) slide.customElements = [];
  const id = element.id || `el-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 5)}`;
  slide.customElements.push({ ...element, id });
  callbacks.onDeckMutated({ forceSync: true });
  showToast(`"${element.name || "요소"}"가 슬라이드에 삽입되었습니다.`);
  return true;
}

export function insertQuickOverlay(kind, callbacks) {
  if (kind === "badge") {
    return addCustomElementToActiveSlide(
      {
        kind: "badge",
        name: "강조 배지",
        text: "KEY HIGHLIGHT",
        x: 9.6,
        y: 0.44,
        w: 2.9,
        h: 0.42,
      },
      callbacks,
    );
  }
  return addCustomElementToActiveSlide(
    {
      kind: "callout",
      name: "핵심 콜아웃 카드",
      title: "핵심 요약 포인트",
      text: "이 카드를 클릭해 우측 인스펙터에서 위치·크기·내용을 자유롭게 수정할 수 있습니다.",
      x: 8.1,
      y: 5.1,
      w: 4.5,
      h: 1.55,
    },
    callbacks,
  );
}

let modalRoot = null;
function ensureModalRoot() {
  if (modalRoot) return modalRoot;
  modalRoot = document.createElement("div");
  modalRoot.id = "insertElementModalBackdrop";
  modalRoot.className = "modal-backdrop hidden";
  modalRoot.addEventListener("click", (e) => {
    if (e.target === modalRoot) closeInsertModal();
  });
  document.body.appendChild(modalRoot);
  return modalRoot;
}

export function closeInsertModal() {
  if (!modalRoot) return;
  modalRoot.classList.add("hidden");
  modalRoot.innerHTML = "";
}

function renderPlacementChips(selectedKey = "right") {
  return `<div class="preset-chip-row" data-placement-group>
    ${Object.entries(PLACEMENT_PRESETS)
      .map(
        ([k, p]) =>
          `<button class="preset-chip${k === selectedKey ? " active" : ""}" type="button" data-place="${k}">${p.label}</button>`,
      )
      .join("")}
  </div>`;
}

export function openChartInsertModal(callbacks, { initialPrompt = "" } = {}) {
  const root = ensureModalRoot();
  let currentPlacement = "right";
  let currentSpec = {
    type: "bar",
    title: "분기별 클라우드 운영 비용 추이",
    subtitle: "자율 거버넌스 도입 이후 절감 효과",
    unit: "억",
    primaryLabel: "도입 후",
    compareLabel: "기존",
    dark: false,
    data: [
      { label: "Q1", value: 120, compareValue: 130, highlight: false },
      { label: "Q2", value: 96, compareValue: 128, highlight: false },
      { label: "Q3", value: 74, compareValue: 126, highlight: false },
      { label: "Q4", value: 58, compareValue: 125, highlight: true },
    ],
  };

  root.innerHTML = `<div class="modal-card wide" role="dialog" aria-modal="true" aria-label="차트 생성 및 삽입">
    <div class="modal-head">
      <h2>차트 생성 · 삽입</h2>
      <button class="btn icon sm subtle" id="closeChartModalBtn" type="button">✕</button>
    </div>
    <div class="modal-ai-bar">
      <input id="chartAiPrompt" type="text" value="${escapeHtml(initialPrompt)}" placeholder="자연어로 요청: 예) 분기별 장애 대응 시간(MTTR) 감소 추이를 선 차트로 그려줘 (Q1 45분, Q2 28분, Q3 14분, Q4 6분)"/>
      <button class="btn primary sm" id="chartAiGenBtn" type="button">✦ AI 차트 생성</button>
    </div>
    <div class="modal-split">
      <div class="insp-stack">
        <div class="field-row">
          <label>차트 유형</label>
          <select id="chartTypeSelect">
            <option value="bar">세로 막대 차트 (Bar)</option>
            <option value="horizontal-bar">가로 막대 차트 (Ranked Bar)</option>
            <option value="line">추이 선 차트 (Line + Area)</option>
            <option value="donut">비중 도넛 차트 (Donut)</option>
            <option value="comparison">전·후 비교 차트 (Comparison)</option>
          </select>
        </div>
        <div class="field-row">
          <label>차트 제목</label>
          <input id="chartTitleInput" type="text" value="${escapeHtml(currentSpec.title)}"/>
        </div>
        <div class="field-row two-col">
          <div>
            <label>보조 설명</label>
            <input id="chartSubInput" type="text" value="${escapeHtml(currentSpec.subtitle)}"/>
          </div>
          <div>
            <label>단위</label>
            <input id="chartUnitInput" type="text" value="${escapeHtml(currentSpec.unit)}" placeholder="%, 억, ms"/>
          </div>
        </div>
        <div class="field-row">
          <label>데이터 (한 줄에 "라벨, 값[, 비교값, *강조]")</label>
          <textarea id="chartRowsInput" rows="5">Q1, 120, 130
Q2, 96, 128
Q3, 74, 126
Q4, 58, 125, *</textarea>
        </div>
        <div class="field-row">
          <label>배치 위치</label>
          ${renderPlacementChips("right")}
        </div>
      </div>
      <div class="insp-stack">
        <label>실시간 테마 연동 프리뷰 (HTML · PPTX 동일 출력)</label>
        <div class="modal-preview-frame" id="chartPreviewFrame">렌더링 중...</div>
        <label class="toggle-inline">
          <input type="checkbox" id="chartDarkCheck"/>
          <span>다크 배경 스타일로 렌더링</span>
        </label>
      </div>
    </div>
    <div class="modal-actions">
      <button class="btn" id="cancelChartModalBtn" type="button">취소</button>
      <button class="btn primary" id="confirmChartInsertBtn" type="button">현재 슬라이드에 삽입</button>
    </div>
  </div>`;

  root.classList.remove("hidden");

  const parseRows = (text) =>
    String(text ?? "")
      .split(/\r?\n/)
      .map((line) => line.trim())
      .filter(Boolean)
      .map((line) => {
        const parts = line.split(",").map((p) => p.trim());
        const label = parts[0] || "항목";
        const value = Number(parts[1] ?? 0) || 0;
        const hasCompare = parts[2] && parts[2] !== "*" && Number.isFinite(Number(parts[2]));
        const compareValue = hasCompare ? Number(parts[2]) : null;
        const highlight = parts.includes("*");
        return { label, value, compareValue, highlight };
      });

  const syncFormFromSpec = (spec) => {
    $("chartTypeSelect").value = spec.type || "bar";
    $("chartTitleInput").value = spec.title || "";
    $("chartSubInput").value = spec.subtitle || "";
    $("chartUnitInput").value = spec.unit || "";
    $("chartDarkCheck").checked = Boolean(spec.dark);
    $("chartRowsInput").value = (spec.data ?? [])
      .map((d) => {
        const cols = [d.label, d.value];
        if (d.compareValue !== null && d.compareValue !== undefined) cols.push(d.compareValue);
        if (d.highlight) cols.push("*");
        return cols.join(", ");
      })
      .join("\n");
  };

  let previewTimer = null;
  const refreshPreview = async () => {
    currentSpec = {
      ...currentSpec,
      type: $("chartTypeSelect").value,
      title: $("chartTitleInput").value.trim() || "차트",
      subtitle: $("chartSubInput").value.trim(),
      unit: $("chartUnitInput").value.trim(),
      dark: $("chartDarkCheck").checked,
      data: parseRows($("chartRowsInput").value),
    };
    try {
      const res = await api.renderChart({ spec: currentSpec, themeId: state.ir?.theme ?? "copilot-luminous" });
      currentSpec = res.spec;
      if ($("chartPreviewFrame")) $("chartPreviewFrame").innerHTML = res.svg;
    } catch (err) {
      if ($("chartPreviewFrame")) $("chartPreviewFrame").textContent = err.message;
    }
  };
  const scheduleRefresh = () => {
    clearTimeout(previewTimer);
    previewTimer = setTimeout(refreshPreview, 120);
  };

  ["chartTypeSelect", "chartTitleInput", "chartSubInput", "chartUnitInput", "chartRowsInput", "chartDarkCheck"].forEach((id) => {
    $(id)?.addEventListener("input", scheduleRefresh);
    $(id)?.addEventListener("change", scheduleRefresh);
  });

  root.querySelectorAll("[data-place]").forEach((btn) => {
    btn.addEventListener("click", () => {
      currentPlacement = btn.dataset.place;
      root.querySelectorAll("[data-place]").forEach((b) => b.classList.toggle("active", b === btn));
    });
  });

  $("chartAiGenBtn")?.addEventListener("click", async () => {
    const prompt = $("chartAiPrompt")?.value.trim();
    if (!prompt) {
      showToast("자연어 차트 요청을 입력하세요.");
      return;
    }
    const btn = $("chartAiGenBtn");
    btn.disabled = true;
    btn.textContent = "생성 중...";
    try {
      const res = await api.generateElement({
        kind: "chart",
        prompt,
        currentSlide: state.ir?.slides?.[state.activeSlideIndex] ?? null,
        themeId: state.ir?.theme ?? "copilot-luminous",
      });
      currentSpec = res.spec;
      syncFormFromSpec(currentSpec);
      if ($("chartPreviewFrame")) $("chartPreviewFrame").innerHTML = res.svg;
      showToast(res.reply || "AI 차트가 생성되었습니다.");
    } catch (err) {
      showToast(`AI 차트 생성 실패: ${err.message}`);
    } finally {
      btn.disabled = false;
      btn.textContent = "✦ AI 차트 생성";
    }
  });

  $("closeChartModalBtn")?.addEventListener("click", closeInsertModal);
  $("cancelChartModalBtn")?.addEventListener("click", closeInsertModal);
  $("confirmChartInsertBtn")?.addEventListener("click", () => {
    const p = PLACEMENT_PRESETS[currentPlacement] ?? PLACEMENT_PRESETS.right;
    addCustomElementToActiveSlide(
      {
        kind: "chart",
        name: currentSpec.title || "데이터 차트",
        caption: currentSpec.subtitle || "",
        spec: currentSpec,
        x: p.x,
        y: p.y,
        w: p.w,
        h: p.h,
      },
      callbacks,
    );
    closeInsertModal();
  });

  refreshPreview();
}

export function openSvgInsertModal(callbacks, { initialPrompt = "" } = {}) {
  const root = ensureModalRoot();
  let currentPlacement = "right";
  let currentSvg = SVG_TEMPLATES.process3.svg;
  let currentName = SVG_TEMPLATES.process3.name;

  root.innerHTML = `<div class="modal-card wide" role="dialog" aria-modal="true" aria-label="그래픽 · 다이어그램 생성">
    <div class="modal-head">
      <h2>그래픽 · 벡터 다이어그램 삽입</h2>
      <button class="btn icon sm subtle" id="closeSvgModalBtn" type="button">✕</button>
    </div>
    <div class="modal-ai-bar">
      <input id="svgAiPrompt" type="text" value="${escapeHtml(initialPrompt)}" placeholder="자연어로 요청: 예) 멀티 구독 실시간 감지에서 자동 복구까지 4단계 흐름도를 깔끔하게 그려줘"/>
      <button class="btn primary sm" id="svgAiGenBtn" type="button">✦ AI 그래픽 생성</button>
    </div>
    <div class="preset-chip-row">
      ${Object.entries(SVG_TEMPLATES)
        .map(([k, t], idx) => `<button class="preset-chip${idx === 0 ? " active" : ""}" type="button" data-svg-tpl="${k}">${t.label}</button>`)
        .join("")}
    </div>
    <div class="modal-split">
      <div class="insp-stack">
        <div class="field-row">
          <label>요소 이름</label>
          <input id="svgNameInput" type="text" value="${escapeHtml(currentName)}"/>
        </div>
        <div class="field-row">
          <label>SVG 코드 (저장 시 자동 보안 정화)</label>
          <textarea id="svgCodeInput" rows="8" style="font-family: ui-monospace, monospace; font-size: 11px;">${escapeHtml(currentSvg)}</textarea>
        </div>
        <div class="field-row">
          <label>배치 위치</label>
          ${renderPlacementChips("right")}
        </div>
      </div>
      <div class="insp-stack">
        <label>실시간 벡터 프리뷰</label>
        <div class="modal-preview-frame" id="svgPreviewFrame"></div>
      </div>
    </div>
    <div class="modal-actions">
      <button class="btn" id="cancelSvgModalBtn" type="button">취소</button>
      <button class="btn primary" id="confirmSvgInsertBtn" type="button">현재 슬라이드에 삽입</button>
    </div>
  </div>`;

  root.classList.remove("hidden");

  const updatePreview = async () => {
    const raw = $("svgCodeInput")?.value ?? "";
    try {
      const res = await api.sanitizeSvg(raw);
      currentSvg = res.svg;
      if ($("svgPreviewFrame")) $("svgPreviewFrame").innerHTML = res.svg;
    } catch (err) {
      if ($("svgPreviewFrame")) $("svgPreviewFrame").textContent = err.message;
    }
  };

  root.querySelectorAll("[data-svg-tpl]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const tpl = SVG_TEMPLATES[btn.dataset.svgTpl];
      if (!tpl) return;
      root.querySelectorAll("[data-svg-tpl]").forEach((b) => b.classList.toggle("active", b === btn));
      $("svgNameInput").value = tpl.name;
      $("svgCodeInput").value = tpl.svg;
      updatePreview();
    });
  });

  root.querySelectorAll("[data-place]").forEach((btn) => {
    btn.addEventListener("click", () => {
      currentPlacement = btn.dataset.place;
      root.querySelectorAll("[data-place]").forEach((b) => b.classList.toggle("active", b === btn));
    });
  });

  $("svgCodeInput")?.addEventListener("input", () => updatePreview());

  $("svgAiGenBtn")?.addEventListener("click", async () => {
    const prompt = $("svgAiPrompt")?.value.trim();
    if (!prompt) {
      showToast("그래픽 생성 요청을 입력하세요.");
      return;
    }
    const btn = $("svgAiGenBtn");
    btn.disabled = true;
    btn.textContent = "생성 중...";
    try {
      const res = await api.generateElement({
        kind: "svg",
        prompt,
        currentSlide: state.ir?.slides?.[state.activeSlideIndex] ?? null,
        themeId: state.ir?.theme ?? "copilot-luminous",
      });
      currentSvg = res.svg;
      currentName = res.name || "AI 벡터 그래픽";
      $("svgNameInput").value = currentName;
      $("svgCodeInput").value = currentSvg;
      if ($("svgPreviewFrame")) $("svgPreviewFrame").innerHTML = currentSvg;
      showToast(res.reply || "벡터 그래픽이 생성되었습니다.");
    } catch (err) {
      showToast(`AI 그래픽 생성 실패: ${err.message}`);
    } finally {
      btn.disabled = false;
      btn.textContent = "✦ AI 그래픽 생성";
    }
  });

  $("closeSvgModalBtn")?.addEventListener("click", closeInsertModal);
  $("cancelSvgModalBtn")?.addEventListener("click", closeInsertModal);
  $("confirmSvgInsertBtn")?.addEventListener("click", () => {
    const p = PLACEMENT_PRESETS[currentPlacement] ?? PLACEMENT_PRESETS.right;
    addCustomElementToActiveSlide(
      {
        kind: "svg",
        name: $("svgNameInput")?.value.trim() || "벡터 다이어그램",
        svg: currentSvg,
        x: p.x,
        y: p.y,
        w: p.w,
        h: p.h,
      },
      callbacks,
    );
    closeInsertModal();
  });

  updatePreview();
}

export function openCaptureInsertModal(callbacks, { initialUrl = "", initialPrompt = "" } = {}) {
  const root = ensureModalRoot();
  let currentPlacement = "right";
  let captured = null;
  const defaultBase = state.consoleBaseUrl || "http://127.0.0.1:5290";

  root.innerHTML = `<div class="modal-card wide" role="dialog" aria-modal="true" aria-label="브라우저 화면 캡처 삽입">
    <div class="modal-head">
      <h2>브라우저 화면 실시간 캡처</h2>
      <button class="btn icon sm subtle" id="closeCaptureModalBtn" type="button">✕</button>
    </div>
    <div class="modal-ai-bar">
      <input id="capAiPrompt" type="text" value="${escapeHtml(initialPrompt)}" placeholder="자연어로 요청: 예) 로컬 FDAI 콘솔의 거버넌스 규칙 화면을 캡처해줘"/>
      <button class="btn subtle sm" id="capAiPlanBtn" type="button">✦ URL 계획 제안</button>
    </div>
    <div class="preset-chip-row">
      <button class="preset-chip" type="button" data-cap-url="${escapeHtml(defaultBase)}/overview/dashboard">콘솔 개요</button>
      <button class="preset-chip" type="button" data-cap-url="${escapeHtml(defaultBase)}/governance/rules">거버넌스 규칙</button>
      <button class="preset-chip" type="button" data-cap-url="${escapeHtml(defaultBase)}/operations/monitoring">실시간 모니터링</button>
      <button class="preset-chip" type="button" data-cap-url="${escapeHtml(defaultBase)}/evidence/audit">감사 증적</button>
    </div>
    <div class="modal-split">
      <div class="insp-stack">
        <div class="field-row">
          <label>캡처 대상 URL</label>
          <input id="capUrlInput" type="url" value="${escapeHtml(initialUrl || `${defaultBase}/governance/rules`)}" placeholder="http://127.0.0.1:5290/..."/>
        </div>
        <div class="field-row two-col">
          <div>
            <label>라벨 / 캡션</label>
            <input id="capLabelInput" type="text" value="실시간 화면 캡처"/>
          </div>
          <div>
            <label>CSS 선택자 (선택 · 특정 영역만 크롭)</label>
            <input id="capSelectorInput" type="text" placeholder="예: main, .card-grid"/>
          </div>
        </div>
        <label class="toggle-inline">
          <input type="checkbox" id="capAllowExternalCheck"/>
          <span>외부 HTTPS URL 캡처 명시적 승인 (사설망·메타데이터 IP는 항상 차단)</span>
        </label>
        <div class="field-row">
          <label>배치 위치</label>
          ${renderPlacementChips("right")}
        </div>
        <button class="btn primary full" id="runCaptureBtn" type="button">브라우저 화면 캡처 실행</button>
      </div>
      <div class="insp-stack">
        <label>캡처 미리보기</label>
        <div class="modal-preview-frame" id="capPreviewFrame">
          <span class="hint">URL을 확인한 뒤 "브라우저 화면 캡처 실행"을 누르세요.</span>
        </div>
      </div>
    </div>
    <div class="modal-actions">
      <button class="btn" id="cancelCaptureModalBtn" type="button">취소</button>
      <button class="btn primary" id="confirmCaptureInsertBtn" type="button" disabled>현재 슬라이드에 삽입</button>
    </div>
  </div>`;

  root.classList.remove("hidden");

  root.querySelectorAll("[data-cap-url]").forEach((btn) => {
    btn.addEventListener("click", () => {
      $("capUrlInput").value = btn.dataset.capUrl;
      $("capLabelInput").value = btn.textContent.trim();
    });
  });

  root.querySelectorAll("[data-place]").forEach((btn) => {
    btn.addEventListener("click", () => {
      currentPlacement = btn.dataset.place;
      root.querySelectorAll("[data-place]").forEach((b) => b.classList.toggle("active", b === btn));
    });
  });

  $("capAiPlanBtn")?.addEventListener("click", async () => {
    const prompt = $("capAiPrompt")?.value.trim();
    if (!prompt) return showToast("자연어 캡처 설명을 입력하세요.");
    const btn = $("capAiPlanBtn");
    btn.disabled = true;
    btn.textContent = "분석 중...";
    try {
      const res = await api.generateElement({
        kind: "capture",
        prompt,
        currentSlide: state.ir?.slides?.[state.activeSlideIndex] ?? null,
      });
      if (res.plan?.url) $("capUrlInput").value = res.plan.url;
      if (res.plan?.label) $("capLabelInput").value = res.plan.label;
      if (res.plan?.selector) $("capSelectorInput").value = res.plan.selector;
      showToast(res.reply || "캡처 계획을 제안했습니다. URL 확인 후 실행하세요.");
    } catch (err) {
      showToast(`캡처 계획 분석 실패: ${err.message}`);
    } finally {
      btn.disabled = false;
      btn.textContent = "✦ URL 계획 제안";
    }
  });

  $("runCaptureBtn")?.addEventListener("click", async () => {
    const url = $("capUrlInput")?.value.trim();
    if (!url) return showToast("캡처할 URL을 입력하세요.");
    const btn = $("runCaptureBtn");
    btn.disabled = true;
    btn.textContent = "Playwright로 캡처 중...";
    try {
      const res = await api.captureUrl({
        url,
        label: $("capLabelInput")?.value.trim() || "화면 캡처",
        selector: $("capSelectorInput")?.value.trim() || "",
        allowExternal: Boolean($("capAllowExternalCheck")?.checked),
      });
      captured = res;
      if ($("capPreviewFrame")) {
        $("capPreviewFrame").innerHTML = `<img src="${res.dataUrl}" alt="${escapeHtml(res.label)}"/>`;
      }
      if ($("confirmCaptureInsertBtn")) $("confirmCaptureInsertBtn").disabled = false;
      showToast("화면 캡처 완료!");
    } catch (err) {
      showToast(`캡처 실패: ${err.message}`);
    } finally {
      btn.disabled = false;
      btn.textContent = "브라우저 화면 캡처 실행";
    }
  });

  $("closeCaptureModalBtn")?.addEventListener("click", closeInsertModal);
  $("cancelCaptureModalBtn")?.addEventListener("click", closeInsertModal);
  $("confirmCaptureInsertBtn")?.addEventListener("click", () => {
    if (!captured) return;
    const p = PLACEMENT_PRESETS[currentPlacement] ?? PLACEMENT_PRESETS.right;
    addCustomElementToActiveSlide(
      {
        kind: "capture",
        name: captured.label || "브라우저 화면 캡처",
        caption: captured.url || "",
        captureKey: captured.captureKey,
        dataUrl: captured.dataUrl,
        x: p.x,
        y: p.y,
        w: p.w,
        h: p.h,
      },
      callbacks,
    );
    closeInsertModal();
  });
}
