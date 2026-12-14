/** Left Panel: Slide Navigation with live scaled 16:9 previews, drag-and-drop reorder, between-slide insertion, duplicate, and delete. */
import { getArchetypeInfo } from "./archetype-meta.js";
import { closeSlideInsertPopover, openSlideInsertPopover } from "./slide-insert-popover.js";
import { createSlideDndController } from "./slides-dnd.js";
import { $, createBlankSlide, escapeHtml, plainTitle, showToast, state } from "./state.js";
import { pushUndoSnapshot } from "./undo.js";

const SLIDE_W = 1536;
const GRIP_SVG = `<svg width="10" height="14" viewBox="0 0 10 14" fill="currentColor" aria-hidden="true"><circle cx="3" cy="3" r="1.15"/><circle cx="7" cy="3" r="1.15"/><circle cx="3" cy="7" r="1.15"/><circle cx="7" cy="7" r="1.15"/><circle cx="3" cy="11" r="1.15"/><circle cx="7" cy="11" r="1.15"/></svg>`;

let navResizeObserver = null;
let dndController = null;
let activeCallbacks = null;
let pendingDropHighlightIdx = -1;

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

function ensureDndController() {
  if (dndController) return dndController;
  dndController = createSlideDndController({
    getListEl: () => $("slideList"),
    getScrollEl: () => document.querySelector("#leftPanel .panel-body"),
    onReorder: (fromIdx, destIdx) => {
      if (!activeCallbacks) return;
      reorderSlide(fromIdx, destIdx, activeCallbacks);
    },
  });
  return dndController;
}

export function cancelSlideNavTransientUi() {
  dndController?.cancel();
  closeSlideInsertPopover();
}

function moveArrayItem(arr, fromIdx, destIdx) {
  if (!Array.isArray(arr) || fromIdx < 0 || fromIdx >= arr.length) return;
  const [item] = arr.splice(fromIdx, 1);
  arr.splice(destIdx, 0, item);
}

export function reorderSlide(fromIdx, destIdx, callbacks) {
  const slides = state.ir?.slides;
  if (!Array.isArray(slides)) return;
  if (fromIdx === destIdx || fromIdx < 0 || destIdx < 0 || fromIdx >= slides.length || destIdx >= slides.length) return;

  pushUndoSnapshot();
  const prevLen = slides.length;
  moveArrayItem(slides, fromIdx, destIdx);
  if (state.parsedSlideElements.length === prevLen) {
    moveArrayItem(state.parsedSlideElements, fromIdx, destIdx);
  }
  if (state.lastMotionSummary.length === prevLen) {
    moveArrayItem(state.lastMotionSummary, fromIdx, destIdx);
  }

  if (state.activeSlideIndex === fromIdx) {
    state.activeSlideIndex = destIdx;
  } else if (fromIdx < state.activeSlideIndex && destIdx >= state.activeSlideIndex) {
    state.activeSlideIndex -= 1;
  } else if (fromIdx > state.activeSlideIndex && destIdx <= state.activeSlideIndex) {
    state.activeSlideIndex += 1;
  }

  pendingDropHighlightIdx = destIdx;
  state.selectedElement = null;
  callbacks.onDeckMutated({ forceSync: true, rerenderStage: true });
  showToast(`슬라이드 ${fromIdx + 1} → ${destIdx + 1} 순서 변경됨`);
}

export function insertSlideAt(insertIdx, archetype, callbacks) {
  if (!state.ir) return;
  const slides = state.ir.slides;
  if (!Array.isArray(slides)) return;

  const clampedIdx = Math.max(0, Math.min(insertIdx, slides.length));
  const prevLen = slides.length;
  pushUndoSnapshot();

  const arch = archetype || "dark-statement";
  const newSlide = createBlankSlide(arch, state.ir.meta?.title || "Presentation");
  slides.splice(clampedIdx, 0, newSlide);
  if (state.parsedSlideElements.length === prevLen) {
    state.parsedSlideElements.splice(clampedIdx, 0, null);
  }
  if (state.lastMotionSummary.length === prevLen) {
    state.lastMotionSummary.splice(clampedIdx, 0, null);
  }

  state.activeSlideIndex = clampedIdx;
  pendingDropHighlightIdx = clampedIdx;
  state.selectedElement = null;
  callbacks.onDeckMutated({ forceSync: true, rerenderStage: true });

  const info = getArchetypeInfo(arch);
  showToast(`${clampedIdx + 1}번 위치에 "${info.label}" 슬라이드 삽입됨`);

  requestAnimationFrame(() => {
    const newItem = $("slideList")?.querySelector(`.slide-nav-item[data-idx="${clampedIdx}"]`);
    newItem?.scrollIntoView({ block: "nearest", behavior: "smooth" });
  });
}

function createInsertSlot(insertIdx, totalSlides, callbacks) {
  const slot = document.createElement("div");
  slot.className = "slide-insert-slot";
  slot.dataset.insertIdx = String(insertIdx);

  const btn = document.createElement("button");
  btn.type = "button";
  btn.className = "slide-insert-btn";
  btn.dataset.insertIdx = String(insertIdx);
  btn.title = `${insertIdx + 1}번 위치에 슬라이드 삽입`;
  btn.setAttribute("aria-label", `${insertIdx + 1}번 위치에 슬라이드 삽입`);
  btn.innerHTML = `<span>+</span><span>삽입</span>`;

  btn.addEventListener("click", (e) => {
    e.stopPropagation();
    openSlideInsertPopover({
      anchorEl: btn,
      insertIdx,
      totalSlides,
      onSelectArchetype: (arch) => insertSlideAt(insertIdx, arch, callbacks),
    });
  });

  slot.appendChild(btn);
  return slot;
}

export function renderSlideList(callbacks) {
  activeCallbacks = callbacks;
  const dnd = ensureDndController();
  const list = $("slideList");
  const slides = state.ir?.slides ?? [];
  if ($("slideCountChip")) $("slideCountChip").textContent = String(slides.length);
  if ($("stageCounter")) {
    $("stageCounter").textContent = slides.length > 0 ? `${state.activeSlideIndex + 1} / ${slides.length}` : "0 / 0";
  }
  if (!list) return;

  list.innerHTML = "";
  const frag = document.createDocumentFragment();
  const highlightIdx = pendingDropHighlightIdx;
  pendingDropHighlightIdx = -1;

  frag.appendChild(createInsertSlot(0, slides.length, callbacks));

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
    item.className = `slide-nav-item${active ? " active" : ""}${idx === highlightIdx ? " just-dropped" : ""}`;
    item.dataset.idx = String(idx);
    item.tabIndex = 0;
    item.setAttribute("aria-label", `슬라이드 ${idx + 1}: ${title} (드래그하여 순서 변경)`);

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
    controls.innerHTML = `<span class="slide-nav-meta" title="${escapeHtml(archInfo.label)} · ${escapeHtml(transType)} · 드래그하여 순서 변경">
        <span class="slide-drag-grip" aria-hidden="true">${GRIP_SVG}</span>
        <span class="slide-nav-arch-name">${escapeHtml(archInfo.label)}</span>
        ${motionCount > 0 ? `<span class="slide-nav-motion-dot" title="PPTX 모션 ${motionCount}개">✦${motionCount}</span>` : ""}
      </span>
      <div class="slide-nav-actions">
        <button class="mini-icon-btn" data-slide-act="dup" data-idx="${idx}" type="button" title="복제">⧉</button>
        <button class="mini-icon-btn" data-slide-act="del" data-idx="${idx}" type="button" title="삭제" ${slides.length <= 1 ? "disabled" : ""}>✕</button>
      </div>`;

    item.appendChild(thumb);
    item.appendChild(controls);

    item.addEventListener("pointerdown", (e) => {
      closeSlideInsertPopover();
      dnd.handlePointerDown(e, item, idx);
    });

    item.addEventListener("keydown", (e) => {
      if (e.altKey && e.key === "ArrowUp" && idx > 0) {
        e.preventDefault();
        reorderSlide(idx, idx - 1, callbacks);
      } else if (e.altKey && e.key === "ArrowDown" && idx < slides.length - 1) {
        e.preventDefault();
        reorderSlide(idx, idx + 1, callbacks);
      } else if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        callbacks.onSelectSlide(idx);
      }
    });

    item.addEventListener("click", (e) => {
      if (dnd.isClickSuppressed()) return;
      const actBtn = e.target.closest("button[data-slide-act]");
      if (!actBtn) {
        callbacks.onSelectSlide(idx);
        return;
      }
      e.stopPropagation();
      handleSlideAction(actBtn.dataset.slideAct, idx, callbacks);
    });

    frag.appendChild(item);
    frag.appendChild(createInsertSlot(idx + 1, slides.length, callbacks));
  });

  list.appendChild(frag);
  ensureNavObserver();
  requestAnimationFrame(() => scaleSlideNavThumbs());
}

function handleSlideAction(act, idx, callbacks) {
  const slides = state.ir?.slides;
  if (!Array.isArray(slides)) return;
  const prevLen = slides.length;

  if (act === "dup") {
    pushUndoSnapshot();
    const copy = structuredClone(slides[idx]);
    copy.id = `${copy.id || "slide"}-copy-${Date.now().toString(36).slice(-4)}`;
    slides.splice(idx + 1, 0, copy);
    if (state.parsedSlideElements.length === prevLen) {
      const clonedThumb = state.parsedSlideElements[idx]?.cloneNode(true) ?? null;
      state.parsedSlideElements.splice(idx + 1, 0, clonedThumb);
    }
    if (state.lastMotionSummary.length === prevLen) {
      state.lastMotionSummary.splice(idx + 1, 0, state.lastMotionSummary[idx] ?? null);
    }
    state.activeSlideIndex = idx + 1;
    pendingDropHighlightIdx = idx + 1;
    state.selectedElement = null;
    callbacks.onDeckMutated({ forceSync: true, rerenderStage: true });
    showToast(`슬라이드 ${idx + 1} 복제됨`);
    return;
  }

  if (act === "del" && slides.length > 1) {
    pushUndoSnapshot();
    slides.splice(idx, 1);
    if (state.parsedSlideElements.length === prevLen) {
      state.parsedSlideElements.splice(idx, 1);
    }
    if (state.lastMotionSummary.length === prevLen) {
      state.lastMotionSummary.splice(idx, 1);
    }
    state.activeSlideIndex = Math.max(0, Math.min(state.activeSlideIndex, slides.length - 1));
    state.selectedElement = null;
    callbacks.onDeckMutated({ forceSync: true, rerenderStage: true });
    showToast("슬라이드가 삭제되었습니다.");
  }
}

export function wireSlideNavEvents(callbacks) {
  activeCallbacks = callbacks;

  $("insertSlideHeaderBtn")?.addEventListener("click", (e) => {
    if (!state.ir) return;
    const slides = state.ir.slides ?? [];
    const insertAt = Math.min(state.activeSlideIndex + 1, slides.length);
    openSlideInsertPopover({
      anchorEl: e.currentTarget,
      insertIdx: insertAt,
      totalSlides: slides.length,
      onSelectArchetype: (arch) => insertSlideAt(insertAt, arch, callbacks),
    });
  });

  $("addSlideBtn")?.addEventListener("click", (e) => {
    if (!state.ir) return;
    const slides = state.ir.slides ?? [];
    const insertAt = slides.length;
    openSlideInsertPopover({
      anchorEl: e.currentTarget,
      insertIdx: insertAt,
      totalSlides: slides.length,
      onSelectArchetype: (arch) => insertSlideAt(insertAt, arch, callbacks),
    });
  });
}
