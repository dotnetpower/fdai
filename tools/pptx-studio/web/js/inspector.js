/** Context-Aware Right Inspector: Premium Slide Inspector, Visual Archetype Picker, Motion Timeline & Element Inspector. */
import { ARCHETYPE_KEYS, getArchetypeInfo, renderArchetypeSvg } from "./archetype-meta.js";
import { renderElementInspector } from "./inspector-element.js";
import { clearSelection, listSelectableElements, selectElementByPrimId } from "./selection.js";
import { applyZoomLayout, playStageMotion } from "./stage.js";
import { $, escapeHtml, markupToTitleRuns, showToast, state, titleRunsToMarkup } from "./state.js";
import { pushTypingSnapshot, pushUndoSnapshot, resetTypingUndoGroup } from "./undo.js";

let inspectorCallbacks = null;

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

function renderArchetypePicker(slide, callbacks) {
  const activeKey = slide.archetype ?? "dark-statement";
  const info = getArchetypeInfo(activeKey);
  if ($("archActiveThumb")) $("archActiveThumb").innerHTML = renderArchetypeSvg(activeKey);
  if ($("archActiveLabel")) $("archActiveLabel").textContent = info.label;
  if ($("archActiveCat")) $("archActiveCat").textContent = info.category;
  if ($("archActiveDesc")) $("archActiveDesc").textContent = info.desc;

  const grid = $("archPickerGrid");
  if (!grid) return;
  grid.innerHTML = ARCHETYPE_KEYS.map((key) => {
    const meta = getArchetypeInfo(key);
    const active = key === activeKey ? " active" : "";
    return `<button class="arch-tile${active}" data-arch-key="${escapeHtml(key)}" type="button" title="${escapeHtml(meta.desc)}">
      <div class="arch-tile-svg">${renderArchetypeSvg(key)}</div>
      <span class="arch-tile-name">${escapeHtml(meta.label)}</span>
    </button>`;
  }).join("");

  grid.querySelectorAll("[data-arch-key]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const nextKey = btn.dataset.archKey;
      if (!nextKey || nextKey === slide.archetype) return;
      pushUndoSnapshot();
      slide.archetype = nextKey;
      $("archPickerDrawer")?.classList.add("hidden");
      $("toggleArchPickerBtn")?.classList.remove("active");
      callbacks.onDeckMutated();
      showToast(`레이아웃 변경: ${getArchetypeInfo(nextKey).label}`);
    });
  });
}

function renderSlideMotionTimeline(slide, callbacks) {
  const summary = state.lastMotionSummary?.[state.activeSlideIndex];
  const items = summary?.items ?? [];
  const disabled = Boolean(slide.motionOverrides?.disabled);

  const toggleEl = $("slideMotionEnabledToggle");
  if (toggleEl) toggleEl.checked = !disabled;

  const countChip = $("slideMotionCountChip");
  if (countChip) countChip.textContent = disabled ? "꺼짐" : `${items.length}개`;

  const listEl = $("slideMotionTimeline");
  if (!listEl) return;

  if (disabled) {
    listEl.innerHTML = `<div class="timeline-empty">이 슬라이드의 요소 진입 모션이 꺼져 있습니다.</div>`;
    return;
  }
  if (items.length === 0) {
    listEl.innerHTML = `<div class="timeline-empty">적용된 요소 애니메이션이 없습니다. 요소를 클릭해 모션을 추가할 수 있습니다.</div>`;
    return;
  }

  const maxEnd = Math.max(600, ...items.map((it) => (it.delayMs ?? 0) + (it.durMs ?? 450)));
  listEl.innerHTML = items
    .map((it) => {
      const leftPct = Math.min(88, Math.round(((it.delayMs ?? 0) / maxEnd) * 100));
      const widthPct = Math.max(10, Math.min(100 - leftPct, Math.round(((it.durMs ?? 450) / maxEnd) * 100)));
      const presetLabel = it.preset === "fade-glide" ? "Glide" : it.preset === "zoom-in" ? "Zoom" : "Fade";
      return `<button class="timeline-row" data-timeline-prim="${escapeHtml(it.primId)}" type="button" title="클릭하여 요소 선택 (${it.delayMs}ms · ${it.durMs}ms)">
        <div class="timeline-row-top">
          <span class="timeline-name">${escapeHtml(it.name)}</span>
          <span class="timeline-meta">${presetLabel} · ${it.delayMs}ms</span>
        </div>
        <div class="timeline-track">
          <span class="timeline-bar" style="left:${leftPct}%;width:${widthPct}%;"></span>
        </div>
      </button>`;
    })
    .join("");

  listEl.querySelectorAll("[data-timeline-prim]").forEach((btn) => {
    btn.addEventListener("click", () => {
      selectElementByPrimId(btn.dataset.timelinePrim, callbacks);
    });
  });
}

function renderSlideElementsQuickList(callbacks) {
  const wrap = $("slideElementsQuickList");
  const countChip = $("slideElementsCountChip");
  if (!wrap) return;
  const elements = listSelectableElements();
  if (countChip) countChip.textContent = String(elements.length);
  if (elements.length === 0) {
    wrap.innerHTML = `<div class="timeline-empty">선택 가능한 요소가 없습니다.</div>`;
    return;
  }
  wrap.innerHTML = elements
    .map((el) => {
      const preview = el.textPreview ? el.textPreview.slice(0, 28) : el.kind;
      return `<button class="layer-chip-btn" data-quick-prim="${escapeHtml(el.primId)}" type="button">
        <span class="layer-chip-name">${escapeHtml(el.name)}</span>
        <span class="layer-chip-preview">${escapeHtml(preview)}</span>
      </button>`;
    })
    .join("");

  wrap.querySelectorAll("[data-quick-prim]").forEach((btn) => {
    btn.addEventListener("click", () => {
      selectElementByPrimId(btn.dataset.quickPrim, callbacks);
    });
  });
}

function updateNotesMetrics(text) {
  const len = String(text ?? "").trim().length;
  const sec = len > 0 ? Math.max(5, Math.round((len / 300) * 60)) : 0;
  if ($("notesMetaChip")) {
    $("notesMetaChip").textContent = len > 0 ? `${len}자 · 약 ${sec}초` : "비어 있음";
  }
}

export function syncSlideInspectorFields(callbacks, { forceSync = false } = {}) {
  const slide = state.ir?.slides?.[state.activeSlideIndex];
  if (!slide) return;

  if ($("fieldArchetype")) $("fieldArchetype").value = slide.archetype ?? "dark-statement";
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
  setInputValueSafe($("fieldTitle"), titleRunsToMarkup(slide.title ?? ""), forceSync);
  setInputValueSafe($("fieldBrandSubtitle"), slide.brandSubtitle ?? "", forceSync);
  setInputValueSafe($("fieldSubtitle"), slide.subtitle ?? "", forceSync);
  setInputValueSafe($("fieldCoverNote"), slide.coverNote ?? "", forceSync);
  setInputValueSafe($("fieldFooter"), slide.footer ?? "", forceSync);
  setInputValueSafe($("fieldNotes"), slide.speakerNotes ?? "", forceSync);
  updateNotesMetrics(slide.speakerNotes ?? "");

  const isCover = slide.archetype === "cover" || slide.archetype === "closing";
  $("brandSubtitleGroup")?.classList.toggle("hidden", !isCover);
  $("coverNoteGroup")?.classList.toggle("hidden", slide.archetype !== "cover");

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

  $("toggleArchPickerBtn")?.addEventListener("click", () => {
    const drawer = $("archPickerDrawer");
    if (!drawer) return;
    const isHidden = drawer.classList.toggle("hidden");
    $("toggleArchPickerBtn")?.classList.toggle("active", !isHidden);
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
