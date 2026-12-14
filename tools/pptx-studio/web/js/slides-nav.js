/** Left Panel: Slide Navigation with live scaled 16:9 slide previews, reorder, add, duplicate, delete. */
import { getArchetypeInfo } from "./archetype-meta.js";
import { $, createBlankSlide, escapeHtml, plainTitle, showToast, state } from "./state.js";
import { pushUndoSnapshot } from "./undo.js";

const SLIDE_W = 1536;
let navResizeObserver = null;

function isDarkArchetype(arch) {
  return arch === "cover" || arch === "dark-statement" || arch === "dark-paradigm-shift" || arch === "closing";
}

function scaleSlideNavThumbs() {
  const list = $("slideList");
  if (!list) return;
  list.querySelectorAll(".slide-nav-thumb").forEach((thumb) => {
    const slide = thumb.querySelector(".ps-slide");
    if (!slide) return;
    const w = thumb.clientWidth;
    if (w > 10) {
      slide.style.transform = `scale(${w / SLIDE_W})`;
    }
  });
}

function ensureNavObserver() {
  if (navResizeObserver || typeof ResizeObserver !== "function") return;
  const list = $("slideList");
  if (!list) return;
  navResizeObserver = new ResizeObserver(() => scaleSlideNavThumbs());
  navResizeObserver.observe(list);
}

export function renderSlideList(callbacks) {
  const list = $("slideList");
  const slides = state.ir?.slides ?? [];
  if ($("slideCountChip")) $("slideCountChip").textContent = String(slides.length);
  if ($("stageCounter")) {
    $("stageCounter").textContent = slides.length > 0 ? `${state.activeSlideIndex + 1} / ${slides.length}` : "0 / 0";
  }
  if (!list) return;

  list.innerHTML = "";
  const frag = document.createDocumentFragment();

  slides.forEach((s, idx) => {
    const active = idx === state.activeSlideIndex;
    const dark = isDarkArchetype(s.archetype);
    const bg = dark ? "#0f172a" : "#ffffff";
    const fg = dark ? "#f8fafc" : "#0f172a";
    const title = plainTitle(s.title) || s.id || `Slide ${idx + 1}`;
    const archInfo = getArchetypeInfo(s.archetype);
    const transType = typeof s.transition === "string" ? s.transition : (s.transition?.type ?? "fade");
    const motionCount = state.lastMotionSummary?.[idx]?.items?.length ?? 0;

    const item = document.createElement("div");
    item.className = `slide-nav-item${active ? " active" : ""}`;
    item.dataset.idx = String(idx);

    const thumb = document.createElement("div");
    thumb.className = "slide-nav-thumb ps-thumb-stage";
    const liveNode = state.parsedSlideElements[idx];
    if (liveNode) {
      thumb.appendChild(liveNode.cloneNode(true));
    } else {
      thumb.classList.add("is-fallback");
      thumb.style.background = bg;
      thumb.style.color = fg;
      thumb.innerHTML = `<div class="slide-nav-fallback-arch">${escapeHtml(archInfo.label)}</div>
        <div class="slide-nav-thumb-title">${escapeHtml(title)}</div>`;
    }

    const numBadge = document.createElement("span");
    numBadge.className = "slide-nav-num";
    numBadge.textContent = String(idx + 1).padStart(2, "0");
    thumb.appendChild(numBadge);

    const controls = document.createElement("div");
    controls.className = "slide-nav-controls";
    controls.innerHTML = `<span class="slide-nav-meta" title="${escapeHtml(archInfo.label)} · ${escapeHtml(transType)}">
        <span class="slide-nav-arch-name">${escapeHtml(archInfo.label)}</span>
        ${motionCount > 0 ? `<span class="slide-nav-motion-dot" title="PPTX 모션 ${motionCount}개">✦${motionCount}</span>` : ""}
      </span>
      <div class="slide-nav-actions">
        <button class="mini-icon-btn" data-slide-act="up" data-idx="${idx}" type="button" title="위로 이동" ${idx === 0 ? "disabled" : ""}>↑</button>
        <button class="mini-icon-btn" data-slide-act="down" data-idx="${idx}" type="button" title="아래로 이동" ${idx === slides.length - 1 ? "disabled" : ""}>↓</button>
        <button class="mini-icon-btn" data-slide-act="dup" data-idx="${idx}" type="button" title="복제">⧉</button>
        <button class="mini-icon-btn" data-slide-act="del" data-idx="${idx}" type="button" title="삭제" ${slides.length <= 1 ? "disabled" : ""}>✕</button>
      </div>`;

    item.appendChild(thumb);
    item.appendChild(controls);

    item.addEventListener("click", (e) => {
      const actBtn = e.target.closest("button[data-slide-act]");
      if (!actBtn) {
        callbacks.onSelectSlide(idx);
        return;
      }
      e.stopPropagation();
      handleSlideAction(actBtn.dataset.slideAct, idx, callbacks);
    });

    frag.appendChild(item);
  });

  list.appendChild(frag);
  ensureNavObserver();
  requestAnimationFrame(() => scaleSlideNavThumbs());
}

function handleSlideAction(act, idx, callbacks) {
  const slides = state.ir?.slides;
  if (!Array.isArray(slides)) return;

  if (act === "up" && idx > 0) {
    pushUndoSnapshot();
    [slides[idx - 1], slides[idx]] = [slides[idx], slides[idx - 1]];
    state.activeSlideIndex = idx - 1;
    state.selectedElement = null;
    callbacks.onDeckMutated();
    return;
  }

  if (act === "down" && idx < slides.length - 1) {
    pushUndoSnapshot();
    [slides[idx], slides[idx + 1]] = [slides[idx + 1], slides[idx]];
    state.activeSlideIndex = idx + 1;
    state.selectedElement = null;
    callbacks.onDeckMutated();
    return;
  }

  if (act === "dup") {
    pushUndoSnapshot();
    const copy = structuredClone(slides[idx]);
    copy.id = `${copy.id || "slide"}-copy-${Date.now().toString(36).slice(-4)}`;
    slides.splice(idx + 1, 0, copy);
    state.activeSlideIndex = idx + 1;
    state.selectedElement = null;
    callbacks.onDeckMutated();
    showToast(`슬라이드 ${idx + 1} 복제됨`);
    return;
  }

  if (act === "del" && slides.length > 1) {
    pushUndoSnapshot();
    slides.splice(idx, 1);
    state.activeSlideIndex = Math.max(0, Math.min(state.activeSlideIndex, slides.length - 1));
    state.selectedElement = null;
    callbacks.onDeckMutated();
    showToast("슬라이드가 삭제되었습니다.");
  }
}

export function wireSlideNavEvents(callbacks) {
  $("addSlideBtn")?.addEventListener("click", () => {
    if (!state.ir) return;
    pushUndoSnapshot();
    const arch = $("addSlideArchetypeSelect")?.value || "dark-statement";
    const newSlide = createBlankSlide(arch, state.ir.meta?.title || "Presentation");
    const insertAt = Math.min(state.activeSlideIndex + 1, state.ir.slides.length);
    state.ir.slides.splice(insertAt, 0, newSlide);
    state.activeSlideIndex = insertAt;
    state.selectedElement = null;
    callbacks.onDeckMutated();
    showToast(`새 ${arch} 슬라이드 추가됨`);
  });
}
