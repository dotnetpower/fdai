/** Fullscreen Presentation Preview (Slideshow) with wheel navigation, real PPTX motion & Morph FLIP, notes & grid. */
import { captureMorphSnapshot, playSlideAnimations, stopSlideAnimations } from "./motion-player.js";
import { $, escapeHtml, plainTitle, state } from "./state.js";
import { attachWheelSlideNav } from "./wheel-nav.js";

const SLIDE_W = 1536;
const SLIDE_H = 864;

let isOpen = false;
let ssIndex = 0;
let showNotes = false;
let showGrid = false;
let motionEnabled = true;
let lastMorphSnapshot = new Map();

export function isSlideshowOpen() {
  return isOpen;
}

function getTransitionSpec(slideMeta) {
  if (!slideMeta) return { type: "fade", speed: "med" };
  if (typeof slideMeta.transition === "string") {
    return { type: slideMeta.transition, speed: "med" };
  }
  return {
    type: slideMeta.transition?.type ?? "fade",
    speed: slideMeta.transition?.speed ?? "med",
  };
}

function renderSlideshowFrame({ animate = true, fromNavigation = false } = {}) {
  const slides = state.ir?.slides ?? [];
  if (slides.length === 0) return;
  ssIndex = Math.max(0, Math.min(ssIndex, slides.length - 1));

  const stage = $("slideshowStage");
  const main = $("slideshowMain");
  if (!stage || !main) return;

  const prevSlideEl = stage.querySelector(".ps-slide");
  if (prevSlideEl) {
    lastMorphSnapshot = fromNavigation ? captureMorphSnapshot(prevSlideEl) : new Map();
    stopSlideAnimations(prevSlideEl);
  } else {
    lastMorphSnapshot = new Map();
  }

  const availW = Math.max(320, main.clientWidth - 64);
  const availH = Math.max(180, main.clientHeight - 108);
  const scale = Math.min(availW / SLIDE_W, availH / SLIDE_H);
  stage.style.width = `${Math.round(SLIDE_W * scale)}px`;
  stage.style.height = `${Math.round(SLIDE_H * scale)}px`;

  const slideMeta = slides[ssIndex];
  const { type: trans, speed } = getTransitionSpec(slideMeta);

  stage.innerHTML = "";
  const node = state.parsedSlideElements[ssIndex];
  let animCount = 0;
  if (node) {
    const clone = node.cloneNode(true);
    clone.style.transform = `scale(${scale})`;
    stage.appendChild(clone);
    const totalAnimEls = clone.querySelectorAll("[data-anim-preset]").length;
    if (animate && motionEnabled) {
      animCount = playSlideAnimations(clone, {
        transition: trans,
        speed,
        prevMorphSnapshot: lastMorphSnapshot,
        playTransition: true,
        playElements: true,
      });
    } else {
      animCount = totalAnimEls;
    }
  }

  $("ssCounter").textContent = `${ssIndex + 1} / ${slides.length}`;
  $("ssProgressFill").style.width = `${((ssIndex + 1) / slides.length) * 100}%`;
  $("ssNotesBody").textContent = slideMeta.speakerNotes || "(발표자 노트가 없습니다.)";

  const motionBadge = $("ssMotionBadge");
  if (motionBadge) {
    const label = trans === "morph" ? "Morph" : trans === "none" ? "Cut" : "Fade";
    motionBadge.textContent = motionEnabled ? `${label} · 모션 ${animCount}` : "모션 꺼짐";
  }

  if (showGrid) renderSlideshowGrid();
}

function goSlideshowStep(dir) {
  const slides = state.ir?.slides ?? [];
  const next = Math.max(0, Math.min(slides.length - 1, ssIndex + dir));
  if (next === ssIndex) return;
  ssIndex = next;
  renderSlideshowFrame({ animate: true, fromNavigation: true });
}

function renderSlideshowGrid() {
  const list = $("ssGridList");
  const slides = state.ir?.slides ?? [];
  if (!list) return;
  list.innerHTML = "";
  slides.forEach((s, idx) => {
    const item = document.createElement("div");
    item.className = `ss-grid-item${idx === ssIndex ? " active" : ""}`;
    item.innerHTML = `<div class="ss-grid-thumb ps-thumb-stage"></div>
      <div class="ss-grid-caption">#${idx + 1} ${escapeHtml(plainTitle(s.title) || s.id)}</div>`;
    const thumb = item.querySelector(".ss-grid-thumb");
    const node = state.parsedSlideElements[idx];
    if (node) thumb.appendChild(node.cloneNode(true));
    item.addEventListener("click", () => {
      ssIndex = idx;
      toggleGrid(false);
      renderSlideshowFrame({ animate: true, fromNavigation: true });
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

function toggleMotion(force) {
  motionEnabled = force !== undefined ? force : !motionEnabled;
  $("ssMotionToggleBtn")?.classList.toggle("active", motionEnabled);
  if (isOpen) renderSlideshowFrame({ animate: motionEnabled, fromNavigation: false });
}

export function openSlideshow(startIdx = state.activeSlideIndex) {
  if (!state.ir?.slides?.length) return;
  isOpen = true;
  ssIndex = Math.max(0, Math.min(startIdx, state.ir.slides.length - 1));
  lastMorphSnapshot = new Map();
  toggleNotes(false);
  toggleGrid(false);
  $("ssMotionToggleBtn")?.classList.toggle("active", motionEnabled);
  $("slideshowOverlay")?.classList.remove("hidden");
  renderSlideshowFrame({ animate: motionEnabled, fromNavigation: false });
}

export function closeSlideshow() {
  if (!isOpen) return;
  const stage = $("slideshowStage");
  stopSlideAnimations(stage?.querySelector(".ps-slide"));
  isOpen = false;
  $("slideshowOverlay")?.classList.add("hidden");
  if (document.fullscreenElement) {
    document.exitFullscreen?.().catch(() => {});
  }
}

export function wireSlideshowEvents() {
  $("startSlideshowBtn")?.addEventListener("click", () => openSlideshow(state.activeSlideIndex));
  $("ssCloseBtn")?.addEventListener("click", closeSlideshow);
  $("ssPrevBtn")?.addEventListener("click", () => goSlideshowStep(-1));
  $("ssNextBtn")?.addEventListener("click", () => goSlideshowStep(1));
  $("ssReplayMotionBtn")?.addEventListener("click", () => {
    if (!isOpen) return;
    renderSlideshowFrame({ animate: true, fromNavigation: false });
  });
  $("ssMotionToggleBtn")?.addEventListener("click", () => toggleMotion());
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

  // Wheel / Trackpad scroll navigates slides in Presentation Preview (excluding notes & grid drawers)
  attachWheelSlideNav($("slideshowOverlay"), {
    canNavigate: (e) => {
      if (!isOpen || showGrid) return false;
      if (e.target.closest("#ssNotesDrawer") || e.target.closest("#ssGridOverlay")) return false;
      return true;
    },
    onStep: (dir) => goSlideshowStep(dir),
  });

  window.addEventListener("resize", () => {
    if (isOpen) renderSlideshowFrame({ animate: false, fromNavigation: false });
  });

  window.addEventListener("keydown", (e) => {
    if (!isOpen) return;
    if (e.key === "Escape") {
      e.preventDefault();
      if (showGrid) toggleGrid(false);
      else closeSlideshow();
    } else if (e.key === "ArrowRight" || e.key === " " || e.key === "PageDown") {
      e.preventDefault();
      goSlideshowStep(1);
    } else if (e.key === "ArrowLeft" || e.key === "PageUp") {
      e.preventDefault();
      goSlideshowStep(-1);
    } else if (e.key === "Home") {
      e.preventDefault();
      ssIndex = 0;
      renderSlideshowFrame({ animate: true, fromNavigation: true });
    } else if (e.key === "End") {
      e.preventDefault();
      ssIndex = Math.max(0, (state.ir?.slides?.length ?? 1) - 1);
      renderSlideshowFrame({ animate: true, fromNavigation: true });
    } else if (e.code === "KeyR" || e.key.toLowerCase() === "r") {
      e.preventDefault();
      renderSlideshowFrame({ animate: true, fromNavigation: false });
    } else if (e.code === "KeyM" || e.key.toLowerCase() === "m") {
      e.preventDefault();
      toggleMotion();
    } else if (e.code === "KeyN" || e.key.toLowerCase() === "n") {
      e.preventDefault();
      toggleNotes();
    } else if (e.code === "KeyG" || e.key.toLowerCase() === "g") {
      e.preventDefault();
      toggleGrid();
    }
  });
}
