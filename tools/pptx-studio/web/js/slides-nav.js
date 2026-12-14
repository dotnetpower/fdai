/** Left Panel: Slide Navigation (thumbnails, reorder, add, duplicate, delete). */
import { $, createBlankSlide, escapeHtml, plainTitle, showToast, state } from "./state.js";
import { pushUndoSnapshot } from "./undo.js";

function isDarkArchetype(arch) {
  return arch === "cover" || arch === "dark-statement" || arch === "dark-paradigm-shift" || arch === "closing";
}

export function renderSlideList(callbacks) {
  const list = $("slideList");
  const slides = state.ir?.slides ?? [];
  if ($("slideCountChip")) $("slideCountChip").textContent = String(slides.length);
  if ($("stageCounter")) {
    $("stageCounter").textContent = slides.length > 0 ? `${state.activeSlideIndex + 1} / ${slides.length}` : "0 / 0";
  }
  if (!list) return;

  list.innerHTML = slides
    .map((s, idx) => {
      const active = idx === state.activeSlideIndex ? "active" : "";
      const dark = isDarkArchetype(s.archetype);
      const bg = dark ? "#0f172a" : "#ffffff";
      const fg = dark ? "#f8fafc" : "#0f172a";
      const title = plainTitle(s.title) || s.id || `Slide ${idx + 1}`;
      return `<div class="slide-nav-item ${active}" data-idx="${idx}">
        <div class="slide-nav-thumb" style="background:${bg};color:${fg};">
          <div style="font-size:9px;opacity:0.7;">${escapeHtml(s.archetype)}</div>
          <div class="slide-nav-thumb-title">${escapeHtml(title)}</div>
        </div>
        <div class="slide-nav-controls">
          <span class="slide-nav-meta">#${idx + 1} · ${escapeHtml(s.transition ?? "fade")}</span>
          <div class="slide-nav-actions">
            <button class="mini-icon-btn" data-slide-act="up" data-idx="${idx}" type="button" title="위로 이동" ${idx === 0 ? "disabled" : ""}>↑</button>
            <button class="mini-icon-btn" data-slide-act="down" data-idx="${idx}" type="button" title="아래로 이동" ${idx === slides.length - 1 ? "disabled" : ""}>↓</button>
            <button class="mini-icon-btn" data-slide-act="dup" data-idx="${idx}" type="button" title="복제">⧉</button>
            <button class="mini-icon-btn" data-slide-act="del" data-idx="${idx}" type="button" title="삭제" ${slides.length <= 1 ? "disabled" : ""}>✕</button>
          </div>
        </div>
      </div>`;
    })
    .join("");

  list.querySelectorAll(".slide-nav-item").forEach((item) => {
    item.addEventListener("click", (e) => {
      const actBtn = e.target.closest("button[data-slide-act]");
      const idx = Number(item.dataset.idx);
      if (!actBtn) {
        callbacks.onSelectSlide(idx);
        return;
      }
      e.stopPropagation();
      const act = actBtn.dataset.slideAct;
      handleSlideAction(act, idx, callbacks);
    });
  });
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
