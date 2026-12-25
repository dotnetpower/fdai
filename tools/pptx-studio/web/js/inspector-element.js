/** Selected Element Inspector: identity, layer switcher, scrubbable geometry, type-specific rich editors & PPTX motion. */
import { renderChartEditor, renderNativeTableEditor } from "./inspector-chart-table.js";
import { renderGeometryControls } from "./inspector-geometry.js";
import { renderCjkOverflowMeterHtml, renderMediaOrSvgRichEditor } from "./inspector-rich-editors.js";
import { getIrFieldValue, listSelectableElements, selectElementByPrimId, setIrFieldValue } from "./selection.js";
import { playStageMotion } from "./stage.js";
import { $, escapeHtml, showToast, state } from "./state.js";
import { pushTypingSnapshot, pushUndoSnapshot, resetTypingUndoGroup } from "./undo.js";

const KIND_LABELS = {
  text: "텍스트",
  shape: "도형 · 카드",
  image: "이미지",
  svg: "벡터 다이어그램",
  chart: "네이티브 차트",
  table: "네이티브 표",
  group: "그룹",
};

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

const ANIM_PRESETS = [
  { id: "fade-glide", label: "Fade+Glide" },
  { id: "fade", label: "Fade" },
  { id: "zoom-in", label: "Zoom" },
  { id: "none", label: "없음" },
];

function wrapSelectionAccent(inputEl) {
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
}

function getEffectiveElementMotion(slide, sel) {
  const ov = slide?.motionOverrides?.byName?.[sel.name];
  if (ov) {
    return {
      preset: ov.preset ?? "fade-glide",
      delayMs: Number(ov.delayMs ?? 120),
      durMs: Number(ov.durMs ?? 450),
    };
  }
  return {
    preset: sel.animPreset || "none",
    delayMs: Number(sel.animDelay ?? 120),
    durMs: Number(sel.animDur ?? 450),
  };
}

function writeElementMotionOverride(slide, sel, patch) {
  const current = getEffectiveElementMotion(slide, sel);
  const next = { ...current, ...patch };
  slide.motionOverrides = {
    ...(slide.motionOverrides ?? {}),
    disabled: false,
    byName: {
      ...(slide.motionOverrides?.byName ?? {}),
      [sel.name]: next,
    },
  };
  sel.animPreset = next.preset;
  sel.animDelay = next.delayMs;
  sel.animDur = next.durMs;
}

export function renderElementInspector(sel, callbacks, { forceSync = false } = {}) {
  const slide = state.ir?.slides?.[state.activeSlideIndex];
  if (!slide || !sel) return;

  if ($("elInspName")) $("elInspName").textContent = sel.name;
  if ($("elKindBadge")) $("elKindBadge").textContent = KIND_LABELS[sel.kind] ?? sel.kind;

  // Phase 1 Scrubbable Geometry, Safe-Margin Guard & 8-way Align/Distribute
  renderGeometryControls(slide, sel, callbacks);

  // Layer quick-switcher
  const layerSelect = $("elLayerSelect");
  if (layerSelect) {
    const layers = listSelectableElements();
    layerSelect.innerHTML = layers
      .map(
        (item, i) =>
          `<option value="${escapeHtml(item.primId)}" ${item.primId === sel.primId ? "selected" : ""}>${i + 1}. ${escapeHtml(item.name)} (${escapeHtml(KIND_LABELS[item.kind] ?? item.kind)})</option>`,
      )
      .join("");
    layerSelect.onchange = () => {
      selectElementByPrimId(layerSelect.value, callbacks);
    };
  }

  const metaEl = $("elInspMeta");
  const fieldsWrap = $("elEditorFields");
  const activeInput = document.activeElement;
  const isEditingSameEl =
    !forceSync &&
    activeInput?.id === "selectedElValueInput" &&
    activeInput?.dataset?.primId === sel.primId;

  if (fieldsWrap && !isEditingSameEl) {
    fieldsWrap.innerHTML = "";
    const currentVal = getIrFieldValue(slide, sel.irField);

    if (sel.irField?.startsWith("custom:")) {
      const customId = sel.irField.slice(7);
      const customList = Array.isArray(slide.customElements) ? slide.customElements : [];
      const customEl = customList.find((c) => c.id === customId);
      if (customEl) {
        if (metaEl) metaEl.textContent = `사용자 삽입 요소 (${customEl.kind.toUpperCase()}) · 좌표·크기·데이터를 직접 편집할 수 있습니다.`;
        const headerWrap = document.createElement("div");
        headerWrap.className = "field-group";
        headerWrap.innerHTML = `<div class="field-row">
            <label>요소 이름</label>
            <input id="customElNameInput" type="text" value="${escapeHtml(customEl.name || "")}"/>
          </div>
          ${
            customEl.kind === "callout" || customEl.kind === "badge" || customEl.kind === "text"
              ? `<div class="field-row">
                  <label>표시 텍스트</label>
                  <textarea id="customElTextInput" rows="3">${escapeHtml(customEl.text || "")}</textarea>
                </div>`
              : ""
          }`;
        fieldsWrap.appendChild(headerWrap);

        if (customEl.kind === "chart" || customEl.kind === "native-chart") {
          renderChartEditor(fieldsWrap, customEl, callbacks);
        } else if (customEl.kind === "table") {
          renderNativeTableEditor(fieldsWrap, customEl, callbacks);
        } else if (customEl.kind === "image" || customEl.kind === "capture" || customEl.kind === "svg") {
          renderMediaOrSvgRichEditor(fieldsWrap, slide, sel, customEl, callbacks);
        }

        const delBtn = document.createElement("button");
        delBtn.id = "deleteCustomElBtn";
        delBtn.type = "button";
        delBtn.className = "btn danger sm full";
        delBtn.textContent = "이 삽입 요소 삭제";
        fieldsWrap.appendChild(delBtn);

        const syncText = () => {
          pushTypingSnapshot(`custom:${customEl.id}`);
          customEl.name = $("customElNameInput")?.value || customEl.name;
          if ($("customElTextInput")) customEl.text = $("customElTextInput").value;
          callbacks.onDeckMutated({ keepSelection: true });
        };
        $("customElNameInput")?.addEventListener("input", syncText);
        $("customElTextInput")?.addEventListener("input", syncText);
        delBtn.addEventListener("click", () => {
          pushUndoSnapshot();
          slide.customElements = customList.filter((c) => c.id !== customId);
          state.selectedElement = null;
          callbacks.onDeckMutated({ forceSync: true, rerenderStage: true });
          showToast("삽입 요소를 삭제했습니다.");
        });
      }
    } else if (sel.kind === "image") {
      if (metaEl) metaEl.textContent = "이미지 요소 · 드래그 또는 버튼으로 즉시 교체할 수 있습니다.";
      renderMediaOrSvgRichEditor(fieldsWrap, slide, sel, null, callbacks);
    } else if (sel.irField === "readonly" || currentVal === undefined || currentVal === null) {
      if (metaEl) metaEl.textContent = "복합 아키타입 구성 요소 · 아래 슬라이드 구조 편집기 또는 표 편집기에서 항목을 직접 추가·수정할 수 있습니다.";
      if (sel.textPreview) {
        const previewBox = document.createElement("div");
        previewBox.className = "readonly-preview";
        previewBox.textContent = sel.textPreview;
        fieldsWrap.appendChild(previewBox);
      }
      if ((Array.isArray(slide.headers) || Array.isArray(slide.columns)) && Array.isArray(slide.rows)) {
        renderNativeTableEditor(fieldsWrap, slide, callbacks);
      }
      const backBtn = document.createElement("button");
      backBtn.type = "button";
      backBtn.className = "btn xs subtle full";
      backBtn.textContent = "슬라이드 구조 편집기로 이동";
      backBtn.addEventListener("click", () => $("deselectElBtn")?.click());
      fieldsWrap.appendChild(backBtn);
    } else {
      const label = FIELD_LABELS[sel.irField] ?? sel.irField;
      if (metaEl) metaEl.textContent = `IR 필드 "${sel.irField}"에 양방향 바인딩되어 실시간 반영됩니다.`;

      const headRow = document.createElement("div");
      headRow.className = "field-label-row";
      const lbl = document.createElement("label");
      lbl.setAttribute("for", "selectedElValueInput");
      lbl.textContent = label;
      headRow.appendChild(lbl);

      const isTitle = sel.irField === "title";
      const isLong =
        isTitle ||
        sel.irField === "subtitle" ||
        sel.irField.includes("body") ||
        sel.irField.includes("Body") ||
        String(currentVal).length > 36;

      const input = document.createElement(isLong ? "textarea" : "input");
      input.id = "selectedElValueInput";
      input.dataset.primId = sel.primId;
      if (isLong) input.rows = isTitle ? 3 : 4;
      else input.type = "text";
      input.value = String(currentVal ?? "");

      if (isTitle) {
        const accentBtn = document.createElement("button");
        accentBtn.type = "button";
        accentBtn.className = "mini-pill-btn";
        accentBtn.textContent = "*강조*";
        accentBtn.title = "선택 텍스트를 강조 색상으로 감싸기";
        accentBtn.addEventListener("click", () => wrapSelectionAccent(input));
        headRow.appendChild(accentBtn);
      }

      fieldsWrap.appendChild(headRow);
      fieldsWrap.appendChild(input);

      const meterWrap = document.createElement("div");
      meterWrap.innerHTML = renderCjkOverflowMeterHtml(input.value, Number(sel.w) || 6, Number(sel.h) || 1.1, isTitle ? 28 : 15);
      fieldsWrap.appendChild(meterWrap);

      input.addEventListener("blur", () => resetTypingUndoGroup());
      input.addEventListener("input", () => {
        pushTypingSnapshot(`el:${state.activeSlideIndex}:${sel.irField}`);
        setIrFieldValue(slide, sel.irField, input.value);
        meterWrap.innerHTML = renderCjkOverflowMeterHtml(input.value, Number(sel.w) || 6, Number(sel.h) || 1.1, isTitle ? 28 : 15);
        callbacks.onDeckMutated({ keepSelection: true });
      });
    }
  }

  renderElementMotionSection(slide, sel, callbacks);
}

function renderElementMotionSection(slide, sel, callbacks) {
  const wrap = $("elMotionControls");
  if (!wrap) return;
  const motion = getEffectiveElementMotion(slide, sel);

  wrap.innerHTML = `<div class="pill-seg" role="group" aria-label="요소 애니메이션 프리셋">
      ${ANIM_PRESETS.map(
        (p) =>
          `<button class="pill-seg-btn${motion.preset === p.id ? " active" : ""}" data-el-anim-preset="${p.id}" type="button">${p.label}</button>`,
      ).join("")}
    </div>
    <div class="motion-sliders">
      <div class="slider-row">
        <span class="slider-label">지연 (Delay)</span>
        <input id="elAnimDelayRange" type="range" min="0" max="1500" step="20" value="${escapeHtml(motion.delayMs)}" ${motion.preset === "none" ? "disabled" : ""}/>
        <span class="slider-val" id="elAnimDelayVal">${escapeHtml(motion.delayMs)}ms</span>
      </div>
      <div class="slider-row">
        <span class="slider-label">길이 (Dur)</span>
        <input id="elAnimDurRange" type="range" min="180" max="1200" step="20" value="${escapeHtml(motion.durMs)}" ${motion.preset === "none" ? "disabled" : ""}/>
        <span class="slider-val" id="elAnimDurVal">${escapeHtml(motion.durMs)}ms</span>
      </div>
    </div>
    <button class="btn sm full" id="elPlayMotionBtn" type="button">▶ 이 슬라이드 PPTX 모션 재생</button>`;

  wrap.querySelectorAll("[data-el-anim-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      pushUndoSnapshot();
      writeElementMotionOverride(slide, sel, { preset: btn.dataset.elAnimPreset });
      renderElementMotionSection(slide, sel, callbacks);
      callbacks.onDeckMutated({ keepSelection: true });
    });
  });

  const delayEl = $("elAnimDelayRange");
  const durEl = $("elAnimDurRange");
  delayEl?.addEventListener("input", () => {
    if ($("elAnimDelayVal")) $("elAnimDelayVal").textContent = `${delayEl.value}ms`;
    pushTypingSnapshot(`motion:${state.activeSlideIndex}:${sel.name}:delay`);
    writeElementMotionOverride(slide, sel, { delayMs: Number(delayEl.value) });
    callbacks.onDeckMutated({ keepSelection: true });
  });
  durEl?.addEventListener("input", () => {
    if ($("elAnimDurVal")) $("elAnimDurVal").textContent = `${durEl.value}ms`;
    pushTypingSnapshot(`motion:${state.activeSlideIndex}:${sel.name}:dur`);
    writeElementMotionOverride(slide, sel, { durMs: Number(durEl.value) });
    callbacks.onDeckMutated({ keepSelection: true });
  });

  $("elPlayMotionBtn")?.addEventListener("click", () => {
    playStageMotion();
  });
}
