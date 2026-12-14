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
    .replaceAll('"', "&quot;");
}

export function titleRunsToMarkup(title) {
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
  return titleRunsToMarkup(title).replaceAll("*", "").replaceAll("\n", " ");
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
  const uid = `slide-${Date.now().toString(36)}`;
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
