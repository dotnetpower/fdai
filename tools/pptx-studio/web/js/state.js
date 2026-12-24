/** Central SPA state, DOM helpers, and IR helpers. */

export const state = {
  view: "home", // "home" | "editor"
  decks: [],
  activeDeckId: null,
  activeDeckIsSample: false,
  activeDeckRevision: 1,
  ir: null,
  facts: null,
  policy: null,
  policyPromptBlock: "",
  themes: [],
  customThemesById: new Map(),
  pinnedCoverBgThemeId: "",
  consoleBaseUrl: "http://127.0.0.1:5290",
  cachedCaptures: {},
  scannedDecks: [],
  comBridgeAvailable: false,
  activeSlideIndex: 0,
  selectedElement: null, // { primId, name, kind, irField, x, y, w, h, rectPx }
  viewMode: "single", // "single" | "grid"
  canvasBg: "dots", // "dots" | "grid" | "clean"
  zoomMode: "fit", // "fit" | "manual"
  zoom: 0.75,
  leftCollapsed: false,
  rightCollapsed: false,
  lastPreviewHtml: "",
  parsedSlideElements: [], // sanitized DOM nodes per slide
  lastMotionSummary: [], // per-slide PPTX transition & animation timelines
  coverPreviewCache: new Map(), // key: deckId|updatedAt -> sanitized .ps-slide node
  lastFactReport: null,
  lastCopyReport: null,
  dirty: false,
};

export const $ = (id) => document.getElementById(id);

export function showToast(msg) {
  const el = $("toast");
  if (!el) return;
  el.textContent = msg;
  el.classList.add("show");
  clearTimeout(el._t);
  el._t = setTimeout(() => el.classList.remove("show"), 2800);
}

export function escapeHtml(str) {
  return String(str ?? "")
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

export function titleRunsToMarkdown(title) {
  if (typeof title === "string") return title;
  if (!Array.isArray(title)) return "";
  return title
    .map((seg) => {
      if (typeof seg === "string") return seg;
      const t = seg.text ?? "";
      return seg.serif || seg.accent ? `*${t}*` : t;
    })
    .join("");
}

export function markupToTitleRuns(markup) {
  const str = String(markup ?? "");
  if (!str.includes("*")) return str;
  const runs = [];
  const regex = /\*([^*]+)\*/g;
  let last = 0;
  let match;
  while ((match = regex.exec(str)) !== null) {
    if (match.index > last) runs.push({ text: str.slice(last, match.index) });
    runs.push({ text: match[1], serif: true, accent: true });
    last = match.index + match[0].length;
  }
  if (last < str.length) runs.push({ text: str.slice(last) });
  return runs.length > 0 ? runs : str;
}

export function plainTitle(title) {
  return titleRunsToMarkdown(title).replaceAll("*", "").replaceAll("\n", " ");
}

export function getActiveThemeRecord() {
  const activeId = state.ir?.theme ?? "copilot-luminous";
  return state.customThemesById.get(activeId) ?? state.themes.find((t) => t.id === activeId) ?? null;
}

export function getCoverBgCandidates() {
  return [...state.customThemesById.values()].filter((prof) =>
    Boolean(prof?.surfaces?.coverBackgroundImage?.dataUrl),
  );
}

export function buildRequestIr() {
  if (!state.ir) return null;
  const activeTheme = getActiveThemeRecord();
  const activeHasOwnBg = Boolean(activeTheme?.surfaces?.coverBackgroundImage?.dataUrl);
  const activeHasOwnClosingBg = Boolean(activeTheme?.surfaces?.closingBackgroundImage?.dataUrl);
  const pinnedProf = state.pinnedCoverBgThemeId
    ? state.customThemesById.get(state.pinnedCoverBgThemeId) ?? null
    : null;
  const pinnedBg = pinnedProf?.surfaces?.coverBackgroundImage ?? null;
  const pinnedClosingBg = pinnedProf?.surfaces?.closingBackgroundImage ?? null;

  const needPinnedCover =
    Boolean(pinnedBg?.dataUrl) && !(activeHasOwnBg && pinnedProf.id === activeTheme.id);
  const needPinnedClosing =
    Boolean(pinnedClosingBg?.dataUrl) && !(activeHasOwnClosingBg && pinnedProf.id === activeTheme.id);

  if (!needPinnedCover && !needPinnedClosing) return state.ir;

  const clonedSlides = (state.ir.slides ?? []).map((slide, idx) => {
    if (
      needPinnedCover &&
      idx === 0 &&
      slide.archetype === "cover" &&
      !slide.backgroundImage?.dataUrl &&
      !slide.backgroundImage?.path
    ) {
      return {
        ...slide,
        backgroundImage: {
          dataUrl: pinnedBg.dataUrl,
          ext: pinnedBg.ext ?? "jpeg",
          coverDark: Boolean(pinnedProf.layout?.coverDark),
          coverTextZone: pinnedProf.layout?.coverTextZone ?? null,
        },
      };
    }
    if (
      needPinnedClosing &&
      slide.archetype === "closing" &&
      !slide.backgroundImage?.dataUrl &&
      !slide.backgroundImage?.path
    ) {
      return {
        ...slide,
        backgroundImage: {
          dataUrl: pinnedClosingBg.dataUrl,
          ext: pinnedClosingBg.ext ?? "jpeg",
          closingDark: Boolean(pinnedProf.layout?.closingDark ?? pinnedClosingBg.closingDark),
        },
      };
    }
    return slide;
  });
  return { ...state.ir, slides: clonedSlides };
}

export function createBlankSlide(archetype = "dark-statement", deckTitle = "Presentation") {
  const uid = `slide-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 5)}`;
  const base = { id: uid, archetype, transition: "fade", footer: deckTitle, speakerNotes: "" };
  switch (archetype) {
    case "cover":
      return { ...base, title: deckTitle, brandSubtitle: "KEYNOTE", subtitle: "부제를 입력하세요", coverNote: "" };
    case "closing":
      return { ...base, title: "감사합니다", subtitle: "질의응답 및 다음 단계" };
    case "chapter-morph":
      return { ...base, eyebrow: "SECTION", title: "새로운 챕터", subtitle: "챕터 핵심 요약" };
    case "bento-kpi":
      return {
        ...base,
        eyebrow: "KEY METRICS",
        title: "핵심 성과 지표",
        kpis: [
          { value: "99.9%", label: "목표 가용성", detail: "SLO 기준" },
          { value: "3x", label: "운영 효율", detail: "자동화 기준" },
          { value: "24/7", label: "상시 감지", detail: "실시간 모니터링" },
        ],
        cards: [
          { title: "핵심 인사이트 1", body: "상세 설명을 입력하세요." },
          { title: "핵심 인사이트 2", body: "상세 설명을 입력하세요." },
        ],
      };
    case "dual-visual-showcase":
      return {
        ...base,
        eyebrow: "ARCHITECTURE",
        title: "비교 및 핵심 구조",
        cards: [
          { title: "영역 A", body: "첫 번째 핵심 내용을 입력하세요." },
          { title: "영역 B", body: "두 번째 핵심 내용을 입력하세요." },
        ],
        bannerText: "핵심 요약 메시지를 입력하세요.",
      };
    case "dark-paradigm-shift":
      return {
        ...base,
        eyebrow: "PARADIGM SHIFT",
        title: "기존 방식에서 새로운 운영 패러다임으로",
        leftColumnTitle: "기존 접근 방식",
        rightColumnTitle: "새로운 운영 접근",
        leftItems: [
          { title: "수동 대응 중심", body: "장애 발생 후 사후 분석에 의존" },
          { title: "분절된 도구", body: "구독·리소스별 컨텍스트 단절" },
        ],
        rightItems: [
          { title: "실시간 자율 감지", body: "상태 변화와 리스크를 즉시 포착" },
          { title: "온톨로지 통합 판단", body: "연관 영향도와 조치 근거를 한눈에 제시" },
        ],
      };
    case "visual-story-split":
      return {
        ...base,
        eyebrow: "KEY STORY",
        title: "핵심 인사이트와 *실행 흐름*",
        subtitle: "주요 맥락을 간결하게 정리합니다.",
        bullets: [
          "첫 번째 핵심 포인트를 입력하세요.",
          "두 번째 핵심 포인트를 입력하세요.",
          "세 번째 핵심 포인트를 입력하세요.",
        ],
        callout: "핵심 요약 문구를 입력하세요.",
      };
    case "ui-showcase":
      return {
        ...base,
        eyebrow: "LIVE CONSOLE",
        title: "실시간 운영 *콘솔 화면*",
        subtitle: "실제 제품 화면과 핵심 동작을 함께 소개합니다.",
        bullets: [
          "실시간 상태 모니터링 및 즉시 경고",
          "영향 범위와 원인을 한 화면에서 파악",
        ],
      };
    case "roadmap-lanes":
      return {
        ...base,
        eyebrow: "EXECUTION ROADMAP",
        title: "단계별 도입 및 실행 로드맵",
        subtitle: "안전한 검증에서 전사 확장까지의 여정",
        lanes: [
          { phase: "Phase 1", title: "환경 연결", period: "1~2주", items: ["구독 온보딩", "읽기 전용 감지 시작"] },
          { phase: "Phase 2", title: "Shadow 검증", period: "3~4주", items: ["정책·알림 기준 정교화", "운영 팀 검수"] },
          { phase: "Phase 3", title: "승인 기반 자동화", period: "5~6주", items: ["Dry-Run 검증", "승인 워크플로 적용"] },
          { phase: "Phase 4", title: "전사 확장", period: "7~8주", items: ["다중 구독 확장", "SLO 리포팅 자동화"] },
        ],
        callouts: [
          { label: "핵심 원칙", text: "모든 자동화 단계는 Dry-Run과 승인 게이트를 거칩니다." },
        ],
      };
    case "architecture-svg":
      return {
        ...base,
        eyebrow: "SYSTEM ARCHITECTURE",
        title: "핵심 *아키텍처* 및 제어 루프",
        diagramAlt: "System Architecture Diagram",
        cards: [
          { title: "1. 감지", body: "실시간 이벤트와 상태 변화 수집" },
          { title: "2. 판단", body: "결정론적 정책과 온톨로지 상관분석" },
          { title: "3. 검증", body: "독립적 관측 기반 결과 확인" },
        ],
      };
    case "icon-matrix":
      return {
        ...base,
        eyebrow: "CAPABILITY MATRIX",
        title: "주요 *기능 영역* 및 연동 범위",
        subtitle: "핵심 역량을 구조화된 매트릭스로 정리합니다.",
        closingTitle: "핵심 가치",
        bullets: ["표준화된 운영 거버넌스", "확장 가능한 연동 구조"],
        items: [
          { title: "실시간 감지", desc: "리소스 변경 및 이상 징후 포착" },
          { title: "보안 점검", desc: "노출 및 취약점 신호 상시 모니터링" },
          { title: "변경 안전성", desc: "배포 전후 영향도 자동 분석" },
          { title: "비용 거버넌스", desc: "유휴 리소스 및 이상 지출 탐지" },
        ],
      };
    default:
      return {
        ...base,
        title: "핵심 메시지를 입력하세요",
        cardTitle: "주요 포인트",
        cardBody: "슬라이드 본문 설명을 입력하세요.",
        pillars: ["항목 1", "항목 2", "항목 3"],
        pillText: "HIGHLIGHT",
      };
  }
}
