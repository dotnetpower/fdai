/** Fullscreen Presentation Preview (Slideshow) mode with notes drawer & grid overview. */
import { $, escapeHtml, plainTitle, state } from "./state.js";

const SLIDE_W = 1536;
const SLIDE_H = 864;

let isOpen = false;
let ssIndex = 0;
let showNotes = false;
let showGrid = false;

export function isSlideshowOpen() {
  return isOpen;
}

function renderSlideshowFrame() {
  const slides = state.ir?.slides ?? [];
  if (slides.length === 0) return;
  ssIndex = Math.max(0, Math.min(ssIndex, slides.length - 1));

  const stage = $("slideshowStage");
  const main = $("slideshowMain");
  if (!stage || !main) return;

  const availW = Math.max(320, main.clientWidth - 64);
  const availH = Math.max(180, main.clientHeight - 108);
  const scale = Math.min(availW / SLIDE_W, availH / SLIDE_H);
  stage.style.width = `${Math.round(SLIDE_W * scale)}px`;
  stage.style.height = `${Math.round(SLIDE_H * scale)}px`;

  const slideMeta = slides[ssIndex];
  const trans = typeof slideMeta.transition === "string" ? slideMeta.transition : (slideMeta.transition?.type ?? "fade");
  stage.classList.remove("trans-fade", "trans-morph");
  void stage.offsetWidth;
  if (trans === "morph") stage.classList.add("trans-morph");
  else if (trans !== "none") stage.classList.add("trans-fade");

  stage.innerHTML = "";
  const node = state.parsedSlideElements[ssIndex];
  if (node) {
    const clone = node.cloneNode(true);
    clone.style.transform = `scale(${scale})`;
    stage.appendChild(clone);
  }

  $("ssCounter").textContent = `${ssIndex + 1} / ${slides.length}`;
  $("ssProgressFill").style.width = `${((ssIndex + 1) / slides.length) * 100}%`;
  $("ssNotesBody").textContent = slideMeta.speakerNotes || "(발표자 노트가 없습니다.)";

  if (showGrid) renderSlideshowGrid();
}

function renderSlideshowGrid() {
  const list = $("ssGridList");
  const slides = state.ir?.slides ?? [];
  if (!list) return;
  list.innerHTML = "";
  slides.forEach((s, idx) => {
    const item = document.createElement("div");
    item.className = `ss-grid-item${idx === ssIndex ? " active" : ""}`;
    item.innerHTML = `<div class="ss-grid-thumb"></div>
      <div class="ss-grid-caption">#${idx + 1} ${escapeHtml(plainTitle(s.title) || s.id)}</div>`;
    const thumb = item.querySelector(".ss-grid-thumb");
    const node = state.parsedSlideElements[idx];
    if (node) thumb.appendChild(node.cloneNode(true));
    item.addEventListener("click", () => {
      ssIndex = idx;
      toggleGrid(false);
      renderSlideshowFrame();
    });
    list.appendChild(item);
  });

  requestAnimationFrame(() => {
    list.querySelectorAll(".ss-grid-thumb").forEach((thumb) => {
      const slide = thumb.querySelector(".ps-slide");
      if (!slide) return;
      slide.style.transform = `scale(${thumb.clientWidth / SLIDE_W})`;
    });
  });
}

function toggleNotes(force) {
  showNotes = force !== undefined ? force : !showNotes;
  $("ssNotesDrawer")?.classList.toggle("hidden", !showNotes);
  $("ssNotesBtn")?.classList.toggle("active", showNotes);
}

function toggleGrid(force) {
  showGrid = force !== undefined ? force : !showGrid;
  $("ssGridOverlay")?.classList.toggle("hidden", !showGrid);
  $("ssGridBtn")?.classList.toggle("active", showGrid);
  if (showGrid) renderSlideshowGrid();
}

export function openSlideshow(startIdx = state.activeSlideIndex) {
  if (!state.ir?.slides?.length) return;
  isOpen = true;
  ssIndex = Math.max(0, Math.min(startIdx, state.ir.slides.length - 1));
  toggleNotes(false);
  toggleGrid(false);
  $("slideshowOverlay")?.classList.remove("hidden");
  renderSlideshowFrame();
}

export function closeSlideshow() {
  if (!isOpen) return;
  isOpen = false;
  $("slideshowOverlay")?.classList.add("hidden");
  if (document.fullscreenElement) {
    document.exitFullscreen?.().catch(() => {});
  }
}

export function wireSlideshowEvents() {
  $("startSlideshowBtn")?.addEventListener("click", () => openSlideshow(state.activeSlideIndex));
  $("ssCloseBtn")?.addEventListener("click", closeSlideshow);
  $("ssPrevBtn")?.addEventListener("click", () => {
    if (ssIndex > 0) {
      ssIndex--;
      renderSlideshowFrame();
    }
  });
  $("ssNextBtn")?.addEventListener("click", () => {
    if (ssIndex < (state.ir?.slides?.length ?? 1) - 1) {
      ssIndex++;
      renderSlideshowFrame();
    }
  });
  $("ssNotesBtn")?.addEventListener("click", () => toggleNotes());
  $("ssGridBtn")?.addEventListener("click", () => toggleGrid());
  $("ssFullscreenBtn")?.addEventListener("click", () => {
    const el = $("slideshowOverlay");
    if (!document.fullscreenElement) {
      el?.requestFullscreen?.().catch(() => {});
    } else {
      document.exitFullscreen?.().catch(() => {});
    }
  });

  window.addEventListener("resize", () => {
    if (isOpen) renderSlideshowFrame();
  });

  window.addEventListener("keydown", (e) => {
    if (!isOpen) return;
    if (e.key === "Escape") {
      e.preventDefault();
      if (showGrid) toggleGrid(false);
      else closeSlideshow();
    } else if (e.key === "ArrowRight" || e.key === " " || e.key === "PageDown") {
      e.preventDefault();
      if (ssIndex < (state.ir?.slides?.length ?? 1) - 1) {
        ssIndex++;
        renderSlideshowFrame();
      }
    } else if (e.key === "ArrowLeft" || e.key === "PageUp") {
      e.preventDefault();
      if (ssIndex > 0) {
        ssIndex--;
        renderSlideshowFrame();
      }
    } else if (e.key === "Home") {
      e.preventDefault();
      ssIndex = 0;
      renderSlideshowFrame();
    } else if (e.key === "End") {
      e.preventDefault();
      ssIndex = Math.max(0, (state.ir?.slides?.length ?? 1) - 1);
      renderSlideshowFrame();
    } else if (e.key.toLowerCase() === "n") {
      e.preventDefault();
      toggleNotes();
    } else if (e.key.toLowerCase() === "g") {
      e.preventDefault();
      toggleGrid();
    }
  });
}
