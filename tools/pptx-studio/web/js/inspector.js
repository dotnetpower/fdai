/** Context-Aware Right Inspector: Premium Slide Inspector, Visual Archetype Picker, Motion Timeline & Element Inspector. */
import {
  ARCHETYPE_CATEGORIES,
  ARCHETYPE_KEYS,
  getArchetypeInfo,
  renderArchetypeSvg,
  searchArchetypes,
} from "./archetype-meta.js";
import { renderElementInspector } from "./inspector-element.js";
import { syncAspectRatioControl, wireAspectRatioControl } from "./inspector-geometry.js";
import { renderLayerTree } from "./inspector-layers.js";
import { renderInteractiveMotionGantt } from "./inspector-motion-gantt.js";
import {
  renderCjkOverflowMeterHtml,
  renderStructuredSlideEditors,
  updateRichNotesMeta,
  wireRichNotesTools,
} from "./inspector-rich-editors.js";
import { renderRightPanelBreadcrumb } from "./right-panel-shell.js";
import { clearSelection } from "./selection.js";
import { applyZoomLayout, playStageMotion } from "./stage.js";
import { $, escapeHtml, markupToTitleRuns, showToast, state, titleRunsToMarkdown } from "./state.js";
import { pushTypingSnapshot, pushUndoSnapshot, resetTypingUndoGroup } from "./undo.js";

let inspectorCallbacks = null;
let archSearchQuery = "";
let archActiveCat = "all";

function setInputValueSafe(el, value, forceSync) {
  if (!el) return;
  if (!forceSync && document.activeElement === el) return;
  if (el.value !== value) el.value = value;
}

function getSlideTransition(slide) {
  if (!slide?.transition) return { type: "fade", speed: "med" };
  if (typeof slide.transition === "string") return { type: slide.transition, speed: "med" };
  return {
    type: slide.transition.type ?? "fade",
    speed: slide.transition.speed ?? "med",
  };
}

function setSlideTransition(slide, patch) {
  const cur = getSlideTransition(slide);
  const next = { ...cur, ...patch };
  slide.transition = next.speed === "med" ? next.type : next;
}

export function renderContextInspector(callbacks, { forceSync = false } = {}) {
  const sel = state.selectedElement;
  const elWrap = $("elementInspectorWrap");
  const slideWrap = $("slideInspectorWrap");
  if (!elWrap || !slideWrap) return;

  renderRightPanelBreadcrumb(callbacks);
  if (sel) {
    slideWrap.classList.add("hidden");
    elWrap.classList.remove("hidden");
    renderElementInspector(sel, callbacks, { forceSync });
  } else {
    elWrap.classList.add("hidden");
    slideWrap.classList.remove("hidden");
    syncSlideInspectorFields(callbacks, { forceSync });
  }
}

function syncArchetypeHiddenSelect(activeKey) {
  const sel = $("fieldArchetype");
  if (!sel) return;
  if (sel.options.length !== ARCHETYPE_KEYS.length) {
    sel.innerHTML = ARCHETYPE_KEYS.map(
      (k) => `<option value="${escapeHtml(k)}">${escapeHtml(k)}</option>`,
    ).join("");
  }
  sel.value = activeKey;
}

function renderArchetypePicker(slide, callbacks) {
  const activeKey = slide.archetype ?? "dark-statement";
  const info = getArchetypeInfo(activeKey);
  syncArchetypeHiddenSelect(activeKey);
  if ($("archActiveThumb")) $("archActiveThumb").innerHTML = renderArchetypeSvg(activeKey);
  if ($("archActiveLabel")) $("archActiveLabel").textContent = info.label;
  if ($("archActiveCat")) $("archActiveCat").textContent = info.category;
  if ($("archActiveDesc")) $("archActiveDesc").textContent = info.desc;

  const catWrap = $("archCatTabs");
  if (catWrap) {
    catWrap.innerHTML = ARCHETYPE_CATEGORIES.map(
      (c) => `<button class="arch-cat-pill${c.id === archActiveCat ? " active" : ""}" type="button" data-arch-cat="${c.id}">${escapeHtml(c.label)}</button>`,
    ).join("");
    catWrap.querySelectorAll("[data-arch-cat]").forEach((btn) => {
      btn.addEventListener("click", () => {
        archActiveCat = btn.dataset.archCat || "all";
        renderArchetypePicker(slide, callbacks);
      });
    });
  }

  const keys = searchArchetypes(archSearchQuery, archActiveCat);
  if ($("archResultCount")) {
    $("archResultCount").textContent = `${keys.length} / ${ARCHETYPE_KEYS.length}개 레이아웃`;
  }

  const grid = $("archPickerGrid");
  if (!grid) return;
  grid.innerHTML =
    keys.length === 0
      ? `<div class="timeline-empty">일치하는 레이아웃이 없습니다.</div>`
      : keys
          .map((key) => {
            const meta = getArchetypeInfo(key);
            const active = key === activeKey ? " active" : "";
            return `<button class="arch-tile${active}" data-arch-key="${escapeHtml(key)}" type="button" title="${escapeHtml(meta.desc)}">
              <div class="arch-tile-svg">${renderArchetypeSvg(key)}</div>
              <span class="arch-tile-name">${escapeHtml(meta.label)}</span>
            </button>`;
          })
          .join("");

  grid.querySelectorAll("[data-arch-key]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const nextKey = btn.dataset.archKey;
      if (!nextKey || nextKey === slide.archetype) return;
      pushUndoSnapshot();
      slide.archetype = nextKey;
      $("archPickerDrawer")?.classList.add("hidden");
      $("toggleArchPickerBtn")?.classList.remove("active");
      callbacks.onDeckMutated({ forceSync: true, rerenderStage: true });
      showToast(`레이아웃 변경: ${getArchetypeInfo(nextKey).label}`);
    });
  });
}

function renderSlideMotionTimeline(slide, callbacks) {
  renderInteractiveMotionGantt(slide, callbacks);
}

function renderSlideElementsQuickList(callbacks) {
  renderLayerTree(callbacks);
}

function updateNotesMetrics(text) {
  updateRichNotesMeta(text);
}

export function syncSlideInspectorFields(callbacks, { forceSync = false } = {}) {
  const slide = state.ir?.slides?.[state.activeSlideIndex];
  if (!slide) return;

  syncAspectRatioControl();
  renderArchetypePicker(slide, callbacks);

  const trans = getSlideTransition(slide);
  document.querySelectorAll("[data-slide-trans]").forEach((b) => {
    b.classList.toggle("active", b.dataset.slideTrans === trans.type);
  });
  document.querySelectorAll("[data-slide-speed]").forEach((b) => {
    b.classList.toggle("active", b.dataset.slideSpeed === trans.speed);
  });
  $("slideSpeedRow")?.classList.toggle("hidden", trans.type === "none");

  setInputValueSafe($("fieldEyebrow"), slide.eyebrow ?? "", forceSync);
  setInputValueSafe($("fieldTitle"), titleRunsToMarkdown(slide.title ?? ""), forceSync);
  setInputValueSafe($("fieldBrandSubtitle"), slide.brandSubtitle ?? "", forceSync);
  setInputValueSafe($("fieldSubtitle"), slide.subtitle ?? "", forceSync);
  setInputValueSafe($("fieldCoverNote"), slide.coverNote ?? "", forceSync);
  setInputValueSafe($("fieldFooter"), slide.footer ?? "", forceSync);
  setInputValueSafe($("fieldNotes"), slide.speakerNotes ?? "", forceSync);
  updateNotesMetrics(slide.speakerNotes ?? "");

  const isCover = slide.archetype === "cover" || slide.archetype === "closing";
  $("brandSubtitleGroup")?.classList.toggle("hidden", !isCover);
  $("coverNoteGroup")?.classList.toggle("hidden", slide.archetype !== "cover");

  const overflowHost = $("slideTitleOverflowHost");
  if (overflowHost) {
    const titleStr = titleRunsToMarkdown(slide.title ?? "");
    overflowHost.innerHTML = renderCjkOverflowMeterHtml(titleStr, 11.4, 1.15, 28);
  }
  renderStructuredSlideEditors(slide, callbacks);
  renderSlideMotionTimeline(slide, callbacks);
  renderSlideElementsQuickList(callbacks);

  if ($("jsonEditor") && (forceSync || document.activeElement !== $("jsonEditor"))) {
    $("jsonEditor").value = JSON.stringify(state.ir, null, 2);
  }
}

export function switchInspectorTab(tabId) {
  document.querySelectorAll("[data-insp-tab]").forEach((b) => {
    const active = b.dataset.inspTab === tabId;
    b.classList.toggle("active", active);
    b.setAttribute("aria-selected", active ? "true" : "false");
  });
  document.querySelectorAll(".insp-pane").forEach((p) => {
    p.classList.toggle("active", p.id === `insp-${tabId}`);
  });
  const rightPanel = $("rightPanel");
  if (rightPanel) {
    const wasAi = rightPanel.classList.contains("is-ai-active");
    const isAi = tabId === "ai";
    rightPanel.classList.toggle("is-ai-active", isAi);
    if (wasAi !== isAi && state.view === "editor" && state.zoomMode === "fit") {
      setTimeout(() => applyZoomLayout(), 220);
    }
  }
  if (tabId === "ai") {
    inspectorCallbacks?.onAiTabShown?.();
  }
}

export function wireInspectorEvents(callbacks) {
  inspectorCallbacks = callbacks;
  document.querySelectorAll("[data-insp-tab]").forEach((btn) => {
    btn.addEventListener("click", () => switchInspectorTab(btn.dataset.inspTab));
  });

  $("deselectElBtn")?.addEventListener("click", () => clearSelection(callbacks));

  wireAspectRatioControl(callbacks);
  wireRichNotesTools(callbacks);

  $("toggleArchPickerBtn")?.addEventListener("click", () => {
    const drawer = $("archPickerDrawer");
    if (!drawer) return;
    const isHidden = drawer.classList.toggle("hidden");
    $("toggleArchPickerBtn")?.classList.toggle("active", !isHidden);
    if (!isHidden) $("archSearchInput")?.focus();
  });

  $("archSearchInput")?.addEventListener("input", (e) => {
    archSearchQuery = e.target.value;
    const slide = state.ir?.slides?.[state.activeSlideIndex];
    if (slide) renderArchetypePicker(slide, callbacks);
  });

  document.querySelectorAll("[data-slide-trans]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const slide = state.ir?.slides?.[state.activeSlideIndex];
      if (!slide) return;
      pushUndoSnapshot();
      setSlideTransition(slide, { type: btn.dataset.slideTrans });
      callbacks.onDeckMutated();
    });
  });

  document.querySelectorAll("[data-slide-speed]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const slide = state.ir?.slides?.[state.activeSlideIndex];
      if (!slide) return;
      pushUndoSnapshot();
      setSlideTransition(slide, { speed: btn.dataset.slideSpeed });
      callbacks.onDeckMutated();
    });
  });

  $("slideMotionEnabledToggle")?.addEventListener("change", (e) => {
    const slide = state.ir?.slides?.[state.activeSlideIndex];
    if (!slide) return;
    pushUndoSnapshot();
    slide.motionOverrides = {
      ...(slide.motionOverrides ?? {}),
      disabled: !e.target.checked,
    };
    callbacks.onDeckMutated();
  });

  $("inspPlayMotionBtn")?.addEventListener("click", () => playStageMotion());

  $("titleWrapAccentBtn")?.addEventListener("click", () => {
    const inputEl = $("fieldTitle");
    if (!inputEl) return;
    const start = inputEl.selectionStart ?? 0;
    const end = inputEl.selectionEnd ?? start;
    const val = inputEl.value;
    if (start === end) {
      inputEl.value = `${val.slice(0, start)}*강조*${val.slice(end)}`;
      inputEl.setSelectionRange(start + 1, start + 3);
    } else {
      const selected = val.slice(start, end);
      const wrapped = selected.startsWith("*") && selected.endsWith("*") ? selected.slice(1, -1) : `*${selected}*`;
      inputEl.value = `${val.slice(0, start)}${wrapped}${val.slice(end)}`;
      inputEl.setSelectionRange(start, start + wrapped.length);
    }
    inputEl.focus();
    inputEl.dispatchEvent(new Event("input", { bubbles: true }));
  });

  const bindField = (id, applyFn, eventName = "input") => {
    const el = $(id);
    if (!el) return;
    el.addEventListener("blur", () => resetTypingUndoGroup());
    el.addEventListener(eventName, () => {
      const slide = state.ir?.slides?.[state.activeSlideIndex];
      if (!slide) return;
      if (eventName === "input") {
        pushTypingSnapshot(`slide:${state.activeSlideIndex}:${id}`);
      } else {
        pushUndoSnapshot();
      }
      applyFn(slide, el.value);
      if (id === "fieldNotes") updateNotesMetrics(el.value);
      callbacks.onDeckMutated();
    });
  };

  bindField("fieldArchetype", (s, v) => { s.archetype = v; }, "change");
  bindField("fieldEyebrow", (s, v) => { s.eyebrow = v; });
  bindField("fieldTitle", (s, v) => { s.title = markupToTitleRuns(v); });
  bindField("fieldBrandSubtitle", (s, v) => { s.brandSubtitle = v; });
  bindField("fieldSubtitle", (s, v) => { s.subtitle = v; });
  bindField("fieldCoverNote", (s, v) => { s.coverNote = v; });
  bindField("fieldFooter", (s, v) => { s.footer = v; });
  bindField("fieldNotes", (s, v) => { s.speakerNotes = v; });

  const closeJsonModal = () => $("jsonModal")?.classList.add("hidden");
  $("openJsonModalBtn")?.addEventListener("click", () => {
    if ($("jsonEditor") && state.ir) {
      $("jsonEditor").value = JSON.stringify(state.ir, null, 2);
    }
    $("jsonModal")?.classList.remove("hidden");
    $("jsonEditor")?.focus();
  });
  $("closeJsonModalBtn")?.addEventListener("click", closeJsonModal);
  $("jsonModal")?.addEventListener("click", (e) => {
    if (e.target === $("jsonModal")) closeJsonModal();
  });

  $("formatJsonBtn")?.addEventListener("click", () => {
    try {
      const parsed = JSON.parse($("jsonEditor").value);
      $("jsonEditor").value = JSON.stringify(parsed, null, 2);
      showToast("JSON 정렬 완료");
    } catch (err) {
      showToast(`JSON 문법 오류: ${err.message}`);
    }
  });

  $("copyJsonBtn")?.addEventListener("click", async () => {
    try {
      await navigator.clipboard.writeText($("jsonEditor")?.value ?? "");
      showToast("Slide IR JSON 복사 완료");
    } catch {
      showToast("복사 실패");
    }
  });

  $("applyJsonBtn")?.addEventListener("click", () => {
    try {
      const parsed = JSON.parse($("jsonEditor").value);
      if (!parsed || !Array.isArray(parsed.slides)) {
        throw new Error("IR JSON에 slides 배열이 필요합니다.");
      }
      pushUndoSnapshot();
      state.ir = parsed;
      state.activeSlideIndex = Math.min(state.activeSlideIndex, Math.max(0, parsed.slides.length - 1));
      state.selectedElement = null;
      if ($("deckTitleInput")) $("deckTitleInput").value = state.ir.meta?.title ?? "Untitled Deck";
      callbacks.onDeckMutated({ forceSync: true });
      closeJsonModal();
      showToast("JSON IR이 적용되었습니다.");
    } catch (err) {
      showToast(`JSON 오류: ${err.message}`);
    }
  });
}
