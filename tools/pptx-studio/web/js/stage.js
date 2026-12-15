/** Center Stage: safe DOM slide mounting, Dot/Grid/Clean canvas, Zoom & Pan, Wheel slide nav, Motion preview. */
import { playSlideAnimations, stopSlideAnimations } from "./motion-player.js";
import { syncSlideUrl } from "./router.js";
import { $, escapeHtml, plainTitle, showToast, state } from "./state.js";
import { attachWheelSlideNav } from "./wheel-nav.js";

const PX_PER_IN = 115.2;
const STAGE_RATIO_DIMS = {
  "16:9": { w: 1536, h: 864 },
  "4:3": { w: Math.round(10 * PX_PER_IN), h: Math.round(7.5 * PX_PER_IN) },
  "16:10": { w: Math.round(10 * PX_PER_IN), h: Math.round(6.25 * PX_PER_IN) },
  "a4-landscape": { w: Math.round(11.693 * PX_PER_IN), h: Math.round(8.268 * PX_PER_IN) },
  "a4-portrait": { w: Math.round(8.268 * PX_PER_IN), h: Math.round(11.693 * PX_PER_IN) },
  "9:16": { w: Math.round(5.625 * PX_PER_IN), h: Math.round(10 * PX_PER_IN) },
};
const FORBIDDEN_TAGS = new Set(["SCRIPT", "IFRAME", "OBJECT", "EMBED", "STYLE", "LINK", "META", "BASE", "FORM"]);

export function getStageDimensions() {
  const raw = String(state.ir?.meta?.aspectRatio || "16:9").trim().toLowerCase();
  return STAGE_RATIO_DIMS[raw] ?? STAGE_RATIO_DIMS["16:9"];
}

/**
 * Sanitize a parsed slide DOM tree before mounting into the editor document.
 * Strips forbidden tags, inline event handlers (on*), and unsafe URLs.
 */
export function sanitizeSlideNode(node) {
  const clone = node.cloneNode(true);
  const walker = document.createTreeWalker(clone, NodeFilter.SHOW_ELEMENT);
  const toRemove = [];
  let cur;
  while ((cur = walker.nextNode())) {
    if (FORBIDDEN_TAGS.has(cur.tagName)) {
      toRemove.push(cur);
      continue;
    }
    for (const attr of [...cur.attributes]) {
      const name = attr.name.toLowerCase();
      if (name.startsWith("on")) {
        cur.removeAttribute(attr.name);
        continue;
      }
      if ((name === "src" || name === "href") && !/^data:image\/(png|jpeg|jpg|svg\+xml|webp);base64,/i.test(attr.value)) {
        cur.removeAttribute(attr.name);
      }
    }
  }
  for (const el of toRemove) el.remove();
  return clone;
}

export function parseSlidesFromPreviewHtml(html) {
  if (!html) return [];
  const doc = new DOMParser().parseFromString(html, "text/html");
  const cards = [...doc.querySelectorAll(".ps-slide-card .ps-slide")];
  return cards.map((slideEl) => sanitizeSlideNode(slideEl));
}

export function computeFitZoom() {
  const wrap = $("stageCanvasWrap");
  if (!wrap) return 0.7;
  const { w, h } = getStageDimensions();
  const availW = Math.max(320, wrap.clientWidth - 64);
  const availH = Math.max(200, wrap.clientHeight - 92);
  return Math.max(0.25, Math.min(1.5, Math.min(availW / w, availH / h)));
}

export function applyZoomLayout() {
  const sizer = $("stageZoomSizer");
  const board = $("canvasStageBoard");
  const host = $("slideHost");
  if (!sizer || !board) return;
  const { w, h } = getStageDimensions();
  document.documentElement.style.setProperty("--stage-w", `${w}px`);
  document.documentElement.style.setProperty("--stage-h", `${h}px`);
  board.style.width = `${w}px`;
  board.style.height = `${h}px`;
  if (host) {
    host.style.width = `${w}px`;
    host.style.height = `${h}px`;
  }
  const z = state.zoomMode === "fit" ? computeFitZoom() : state.zoom;
  state.zoom = Number(z.toFixed(3));
  sizer.style.width = `${Math.round(w * state.zoom)}px`;
  sizer.style.height = `${Math.round(h * state.zoom)}px`;
  board.style.transform = `scale(${state.zoom})`;

  const sel = $("zoomSelect");
  if (sel) {
    if (state.zoomMode === "fit") {
      sel.value = "fit";
    } else {
      const match = [...sel.options].find((o) => Math.abs(Number(o.value) - state.zoom) < 0.02);
      if (match) sel.value = match.value;
    }
  }
  const floatZoom = $("stageFloatZoomBtn");
  if (floatZoom) {
    floatZoom.textContent = state.zoomMode === "fit" ? `맞춤 (${Math.round(state.zoom * 100)}%)` : `${Math.round(state.zoom * 100)}%`;
  }
}

export function setZoom(value) {
  if (value === "fit") {
    state.zoomMode = "fit";
  } else {
    state.zoomMode = "manual";
    state.zoom = Math.max(0.35, Math.min(2.0, Number(value) || 1));
  }
  applyZoomLayout();
}

export function stepZoom(delta) {
  const current = state.zoomMode === "fit" ? computeFitZoom() : state.zoom;
  setZoom(Math.round((current + delta) * 100) / 100);
}

export function applyCanvasBackground(mode) {
  state.canvasBg = mode;
  const wrap = $("stageCanvasWrap");
  if (!wrap) return;
  wrap.classList.remove("bg-dots", "bg-grid", "bg-clean");
  wrap.classList.add(`bg-${mode}`);
  document.querySelectorAll("[data-canvas-bg]").forEach((btn) => {
    btn.classList.toggle("active", btn.dataset.canvasBg === mode);
  });
  try {
    localStorage.setItem("fdai-pptx-canvas-bg", mode);
  } catch {
    // ignore
  }
}

export function renderStageSlide(callbacks) {
  const host = $("slideHost");
  const sizer = $("stageZoomSizer");
  const gridWrap = $("stageGridWrap");
  if (!host || !sizer || !gridWrap) return;

  if (state.viewMode === "grid") {
    sizer.classList.add("hidden");
    gridWrap.classList.remove("hidden");
    renderGridOverview(callbacks);
    return;
  }

  gridWrap.classList.add("hidden");
  sizer.classList.remove("hidden");
  host.innerHTML = "";
  const slideNode = state.parsedSlideElements[state.activeSlideIndex];
  if (slideNode) {
    host.appendChild(slideNode.cloneNode(true));
  }
  applyZoomLayout();
  callbacks.onSlideMounted?.();
}

function renderGridOverview(callbacks) {
  const gridWrap = $("stageGridWrap");
  const slides = state.ir?.slides ?? [];
  gridWrap.innerHTML = "";
  slides.forEach((s, idx) => {
    const card = document.createElement("div");
    card.className = `grid-slide-card${idx === state.activeSlideIndex ? " active" : ""}`;
    card.innerHTML = `<div class="grid-card-stage"></div>
      <div class="grid-card-foot">
        <span>#${idx + 1} ${escapeHtml(plainTitle(s.title) || s.id)}</span>
        <span class="count-chip">${escapeHtml(s.archetype)}</span>
      </div>`;
    const stage = card.querySelector(".grid-card-stage");
    const slideNode = state.parsedSlideElements[idx];
    if (slideNode) {
      stage.appendChild(slideNode.cloneNode(true));
    }
    card.addEventListener("click", () => {
      state.activeSlideIndex = idx;
      state.viewMode = "single";
      $("viewSingleBtn")?.classList.add("active");
      $("viewGridBtn")?.classList.remove("active");
      callbacks.onSelectSlide(idx);
    });
    gridWrap.appendChild(card);
  });

  requestAnimationFrame(() => {
    gridWrap.querySelectorAll(".grid-card-stage").forEach((stage) => {
      const slide = stage.querySelector(".ps-slide");
      if (!slide) return;
      const scale = stage.clientWidth / SLIDE_W;
      slide.style.transform = `scale(${scale})`;
    });
  });
}

export function wireStageEvents(callbacks) {
  const wrap = $("stageCanvasWrap");

  document.querySelectorAll("[data-canvas-bg]").forEach((btn) => {
    btn.addEventListener("click", () => applyCanvasBackground(btn.dataset.canvasBg));
  });

  $("zoomSelect")?.addEventListener("change", (e) => {
    const val = e.target.value;
    setZoom(val === "fit" ? "fit" : Number(val));
  });
  $("zoomInBtn")?.addEventListener("click", () => stepZoom(0.15));
  $("zoomOutBtn")?.addEventListener("click", () => stepZoom(-0.15));

  $("viewSingleBtn")?.addEventListener("click", () => {
    state.viewMode = "single";
    $("viewSingleBtn")?.classList.add("active");
    $("viewGridBtn")?.classList.remove("active");
    renderStageSlide(callbacks);
    if (state.activeDeckId) syncSlideUrl(state.activeDeckId, state.activeSlideIndex, "single");
  });
  $("viewGridBtn")?.addEventListener("click", () => {
    state.viewMode = "grid";
    $("viewGridBtn")?.classList.add("active");
    $("viewSingleBtn")?.classList.remove("active");
    renderStageSlide(callbacks);
    if (state.activeDeckId) syncSlideUrl(state.activeDeckId, state.activeSlideIndex, "grid");
  });

  // Ctrl + Mouse Wheel Zoom
  wrap?.addEventListener(
    "wheel",
    (e) => {
      if (!e.ctrlKey && !e.metaKey) return;
      e.preventDefault();
      stepZoom(e.deltaY < 0 ? 0.1 : -0.1);
    },
    { passive: false },
  );

  // Mouse Wheel / Trackpad Vertical Scroll -> Slide Page Navigation
  attachWheelSlideNav(wrap, {
    canNavigate: (e) => {
      if (state.view !== "editor" || state.viewMode !== "single") return false;
      const slides = state.ir?.slides ?? [];
      if (slides.length <= 1) return false;
      const scrollableY = wrap.scrollHeight > wrap.clientHeight + 8;
      if (!scrollableY) return true;
      const atTop = wrap.scrollTop <= 2;
      const atBottom = wrap.scrollTop + wrap.clientHeight >= wrap.scrollHeight - 2;
      return (e.deltaY < 0 && atTop) || (e.deltaY > 0 && atBottom);
    },
    onStep: (dir) => {
      const slides = state.ir?.slides ?? [];
      const next = Math.max(0, Math.min(slides.length - 1, state.activeSlideIndex + dir));
      if (next !== state.activeSlideIndex) {
        callbacks.onSelectSlide(next);
      }
    },
  });

  $("playStageMotionBtn")?.addEventListener("click", () => {
    playStageMotion();
  });

  // Space + Drag Panning
  let spaceDown = false;
  let panning = false;
  let startX = 0;
  let startY = 0;
  let scrollL = 0;
  let scrollT = 0;

  window.addEventListener("keydown", (e) => {
    if (e.code === "Space" && !isTextInput(e.target) && state.view === "editor") {
      spaceDown = true;
      wrap?.classList.add("pan-ready");
    }
  });
  window.addEventListener("keyup", (e) => {
    if (e.code === "Space") {
      spaceDown = false;
      panning = false;
      wrap?.classList.remove("pan-ready", "panning");
    }
  });

  wrap?.addEventListener("mousedown", (e) => {
    if (!spaceDown && e.button !== 1) return;
    e.preventDefault();
    panning = true;
    startX = e.clientX;
    startY = e.clientY;
    scrollL = wrap.scrollLeft;
    scrollT = wrap.scrollTop;
    wrap.classList.add("panning");
  });

  window.addEventListener("mousemove", (e) => {
    if (!panning || !wrap) return;
    wrap.scrollLeft = scrollL - (e.clientX - startX);
    wrap.scrollTop = scrollT - (e.clientY - startY);
  });

  window.addEventListener("mouseup", () => {
    if (!panning) return;
    panning = false;
    wrap?.classList.remove("panning");
  });

  window.addEventListener("resize", () => {
    if (state.view === "editor" && state.viewMode === "single" && state.zoomMode === "fit") {
      applyZoomLayout();
    }
  });
}

export function playStageMotion() {
  const host = $("slideHost");
  const slideEl = host?.querySelector(".ps-slide");
  const slideMeta = state.ir?.slides?.[state.activeSlideIndex];
  if (!slideEl || !slideMeta) return 0;
  stopSlideAnimations(slideEl);
  const trans = typeof slideMeta.transition === "string" ? slideMeta.transition : (slideMeta.transition?.type ?? "fade");
  const speed = typeof slideMeta.transition === "object" ? (slideMeta.transition?.speed ?? "med") : "med";
  const count = playSlideAnimations(slideEl, {
    transition: trans,
    speed,
    playTransition: true,
    playElements: true,
  });
  showToast(count > 0 ? `PPTX 모션 재생 (${count}개 요소 · ${trans})` : `슬라이드 전환 재생 (${trans})`);
  return count;
}

function isTextInput(el) {
  if (!el) return false;
  const tag = el.tagName;
  return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || el.isContentEditable;
}
