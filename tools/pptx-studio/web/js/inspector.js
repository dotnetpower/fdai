/** Context-Aware Right Inspector: Element Inspector <-> Slide Inspector + Raw JSON tab. */
import { clearSelection, getIrFieldValue, setIrFieldValue } from "./selection.js";
import { $, escapeHtml, markupToTitleRuns, showToast, state, titleRunsToMarkup } from "./state.js";
import { pushUndoSnapshot } from "./undo.js";

const FIELD_LABELS = {
  title: "헤드라인 (*강조* 지원)",
  subtitle: "서브타이틀",
  brandSubtitle: "브랜드 부제",
  eyebrow: "Eyebrow 배지",
  coverNote: "하단 참고 설명",
  footer: "푸터",
  cardTitle: "카드 제목",
  cardBody: "카드 본문",
  pillText: "하이라이트 필",
};

export function renderContextInspector(callbacks) {
  const sel = state.selectedElement;
  const elWrap = $("elementInspectorWrap");
  const slideWrap = $("slideInspectorWrap");
  if (!elWrap || !slideWrap) return;

  if (sel) {
    slideWrap.classList.add("hidden");
    elWrap.classList.remove("hidden");
    renderElementInspector(sel, callbacks);
  } else {
    elWrap.classList.add("hidden");
    slideWrap.classList.remove("hidden");
    syncSlideInspectorFields();
  }
}

function renderElementInspector(sel, callbacks) {
  const slide = state.ir?.slides?.[state.activeSlideIndex];
  $("elInspName").textContent = sel.name;
  $("elGeomX").textContent = `${sel.x}"`;
  $("elGeomY").textContent = `${sel.y}"`;
  $("elGeomW").textContent = `${sel.w}"`;
  $("elGeomH").textContent = `${sel.h}"`;

  const metaEl = $("elInspMeta");
  const fieldsWrap = $("elEditorFields");
  fieldsWrap.innerHTML = "";

  if (!slide) return;

  if (sel.irField === "media") {
    metaEl.textContent = `유형: ${sel.kind} · 시각 에셋 (SVG/PNG 캡처). 디자인 탭 또는 검수 탭의 콘솔 캡처로 갱신할 수 있습니다.`;
    return;
  }

  const currentVal = getIrFieldValue(slide, sel.irField);
  if (sel.irField === "readonly" || currentVal === undefined || currentVal === null) {
    metaEl.textContent = `유형: ${sel.kind} · 레이아웃 장식 또는 복합 요소입니다. 텍스트 편집은 슬라이드 속성 또는 JSON 탭에서 수정하세요.`;
    if (sel.textPreview) {
      fieldsWrap.innerHTML = `<label>렌더링된 텍스트</label><textarea rows="3" readonly>${escapeHtml(sel.textPreview)}</textarea>`;
    }
    return;
  }

  const labelText = FIELD_LABELS[sel.irField] ?? `IR 필드 (${sel.irField})`;
  metaEl.textContent = `유형: ${sel.kind} · 바인딩: ${sel.irField}`;

  const label = document.createElement("label");
  label.textContent = labelText;
  label.htmlFor = "selectedElValueInput";

  const isMultiline = String(currentVal).length > 40 || String(currentVal).includes("\n") || sel.irField.includes("Body") || sel.irField.includes("body") || sel.irField === "title" || sel.irField === "subtitle";
  const input = document.createElement(isMultiline ? "textarea" : "input");
  input.id = "selectedElValueInput";
  if (isMultiline) input.rows = 4;
  else input.type = "text";
  input.value = String(currentVal);

  let snapshotTaken = false;
  input.addEventListener("focus", () => {
    snapshotTaken = false;
  });
  input.addEventListener("input", () => {
    if (!snapshotTaken) {
      pushUndoSnapshot();
      snapshotTaken = true;
    }
    setIrFieldValue(slide, sel.irField, input.value);
    callbacks.onDeckMutated({ keepSelection: true });
  });

  fieldsWrap.appendChild(label);
  fieldsWrap.appendChild(input);
}

export function syncSlideInspectorFields() {
  const slide = state.ir?.slides?.[state.activeSlideIndex];
  if (!slide) return;
  if ($("fieldArchetype")) $("fieldArchetype").value = slide.archetype ?? "dark-statement";
  if ($("fieldTransition")) {
    $("fieldTransition").value = typeof slide.transition === "string" ? slide.transition : (slide.transition?.type ?? "fade");
  }
  if ($("fieldEyebrow")) $("fieldEyebrow").value = slide.eyebrow ?? "";
  if ($("fieldTitle")) $("fieldTitle").value = titleRunsToMarkup(slide.title ?? "");
  if ($("fieldBrandSubtitle")) $("fieldBrandSubtitle").value = slide.brandSubtitle ?? "";
  if ($("fieldSubtitle")) $("fieldSubtitle").value = slide.subtitle ?? "";
  if ($("fieldCoverNote")) $("fieldCoverNote").value = slide.coverNote ?? "";
  if ($("fieldFooter")) $("fieldFooter").value = slide.footer ?? "";
  if ($("fieldNotes")) $("fieldNotes").value = slide.speakerNotes ?? "";

  const isCover = slide.archetype === "cover" || slide.archetype === "closing";
  $("brandSubtitleGroup")?.classList.toggle("hidden", !isCover);
  $("coverNoteGroup")?.classList.toggle("hidden", slide.archetype !== "cover");

  if ($("jsonEditor")) {
    $("jsonEditor").value = JSON.stringify(state.ir, null, 2);
  }
}

export function switchInspectorTab(tabId) {
  document.querySelectorAll("[data-insp-tab]").forEach((b) => {
    b.classList.toggle("active", b.dataset.inspTab === tabId);
  });
  document.querySelectorAll(".insp-pane").forEach((p) => {
    p.classList.toggle("active", p.id === `insp-${tabId}`);
  });
}

export function wireInspectorEvents(callbacks) {
  document.querySelectorAll("[data-insp-tab]").forEach((btn) => {
    btn.addEventListener("click", () => switchInspectorTab(btn.dataset.inspTab));
  });

  $("deselectElBtn")?.addEventListener("click", () => clearSelection(callbacks));

  const bindField = (id, applyFn, eventName = "input") => {
    const el = $(id);
    if (!el) return;
    let snapped = false;
    el.addEventListener("focus", () => {
      snapped = false;
    });
    el.addEventListener(eventName, () => {
      const slide = state.ir?.slides?.[state.activeSlideIndex];
      if (!slide) return;
      if (!snapped) {
        pushUndoSnapshot();
        snapped = true;
      }
      applyFn(slide, el.value);
      callbacks.onDeckMutated();
    });
  };

  bindField("fieldArchetype", (s, v) => {
    s.archetype = v;
  }, "change");
  bindField("fieldTransition", (s, v) => {
    s.transition = v;
  }, "change");
  bindField("fieldEyebrow", (s, v) => {
    s.eyebrow = v;
  });
  bindField("fieldTitle", (s, v) => {
    s.title = markupToTitleRuns(v);
  });
  bindField("fieldBrandSubtitle", (s, v) => {
    s.brandSubtitle = v;
  });
  bindField("fieldSubtitle", (s, v) => {
    s.subtitle = v;
  });
  bindField("fieldCoverNote", (s, v) => {
    s.coverNote = v;
  });
  bindField("fieldFooter", (s, v) => {
    s.footer = v;
  });
  bindField("fieldNotes", (s, v) => {
    s.speakerNotes = v;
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
      callbacks.onDeckMutated();
      showToast("JSON IR이 적용되었습니다.");
    } catch (err) {
      showToast(`JSON 오류: ${err.message}`);
    }
  });
}
