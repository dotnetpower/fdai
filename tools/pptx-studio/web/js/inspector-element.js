/** Selected Element Inspector: identity, layer switcher, geometry, content editor, and PPTX motion controls. */
import { getIrFieldValue, listSelectableElements, selectElementByPrimId, setIrFieldValue } from "./selection.js";
import { playStageMotion } from "./stage.js";
import { $, escapeHtml, state } from "./state.js";
import { pushTypingSnapshot, pushUndoSnapshot, resetTypingUndoGroup } from "./undo.js";

const KIND_LABELS = {
  text: "텍스트",
  shape: "도형 · 카드",
  image: "이미지",
  svg: "벡터 다이어그램",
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
  if ($("elGeomX")) $("elGeomX").textContent = `${sel.x}"`;
  if ($("elGeomY")) $("elGeomY").textContent = `${sel.y}"`;
  if ($("elGeomW")) $("elGeomW").textContent = `${sel.w}"`;
  if ($("elGeomH")) $("elGeomH").textContent = `${sel.h}"`;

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

  // Content editor (preserve focus if user is actively typing in this element's input)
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
        if (metaEl) metaEl.textContent = `사용자 삽입 요소 (${customEl.kind.toUpperCase()}) · 위치·크기·내용을 직접 조정할 수 있습니다.`;
        fieldsWrap.innerHTML = `<div class="field-row">
            <label>요소 이름</label>
            <input id="customElNameInput" type="text" value="${escapeHtml(customEl.name || "")}"/>
          </div>
          <div class="geom-input-grid">
            <div class="geom-input-cell"><span>X (in)</span><input id="customElX" type="number" step="0.1" value="${Number(customEl.x ?? 6.4).toFixed(2)}"/></div>
            <div class="geom-input-cell"><span>Y (in)</span><input id="customElY" type="number" step="0.1" value="${Number(customEl.y ?? 1.7).toFixed(2)}"/></div>
            <div class="geom-input-cell"><span>W (in)</span><input id="customElW" type="number" step="0.1" value="${Number(customEl.w ?? 6.0).toFixed(2)}"/></div>
            <div class="geom-input-cell"><span>H (in)</span><input id="customElH" type="number" step="0.1" value="${Number(customEl.h ?? 4.2).toFixed(2)}"/></div>
          </div>
          ${customEl.kind === "callout" || customEl.kind === "badge" ? `<div class="field-row">
            <label>표시 텍스트</label>
            <textarea id="customElTextInput" rows="3">${escapeHtml(customEl.text || "")}</textarea>
          </div>` : ""}
          <button class="btn danger sm full" id="deleteCustomElBtn" type="button">이 삽입 요소 삭제</button>`;

        const applyGeom = () => {
          pushTypingSnapshot();
          customEl.name = $("customElNameInput")?.value || customEl.name;
          customEl.x = Number($("customElX")?.value) || customEl.x;
          customEl.y = Number($("customElY")?.value) || customEl.y;
          customEl.w = Number($("customElW")?.value) || customEl.w;
          customEl.h = Number($("customElH")?.value) || customEl.h;
          if ($("customElTextInput")) customEl.text = $("customElTextInput").value;
          callbacks.onDeckMutated({ keepSelection: true });
        };

        ["customElNameInput", "customElX", "customElY", "customElW", "customElH", "customElTextInput"].forEach((id) => {
          $(id)?.addEventListener("change", applyGeom);
        });
        $("deleteCustomElBtn")?.addEventListener("click", () => {
          pushUndoSnapshot();
          slide.customElements = customList.filter((c) => c.id !== customId);
          state.selectedElement = null;
          callbacks.onDeckMutated({ forceSync: true });
        });
      }
    } else if (sel.irField === "media") {
      if (metaEl) metaEl.textContent = "시각 에셋 (PNG/SVG) · 검수 탭의 콘솔 캡처 또는 디자인 탭에서 교체할 수 있습니다.";
      if (sel.mediaSrc) {
        fieldsWrap.innerHTML = `<div class="media-preview-box">
          <img src="${escapeHtml(sel.mediaSrc)}" alt="${escapeHtml(sel.name)}"/>
          <div class="media-preview-foot"><span>${escapeHtml(sel.w)}" × ${escapeHtml(sel.h)}"</span><span>${escapeHtml(sel.kind.toUpperCase())}</span></div>
        </div>`;
      }
    } else if (sel.irField === "readonly" || currentVal === undefined || currentVal === null) {
      if (metaEl) metaEl.textContent = "복합 레이아웃 요소 · 텍스트 직접 편집은 슬라이드 속성 또는 JSON 탭에서 수정하세요.";
      if (sel.textPreview) {
        fieldsWrap.innerHTML = `<label>렌더링된 텍스트 미리보기</label><textarea rows="3" readonly>${escapeHtml(sel.textPreview)}</textarea>`;
      }
    } else {
      const labelText = FIELD_LABELS[sel.irField] ?? `콘텐츠 (${sel.irField})`;
      if (metaEl) metaEl.textContent = `IR 바인딩: ${sel.irField}${sel.morphKey ? ` · Morph 객체 (${sel.morphKey})` : ""}`;

      const headRow = document.createElement("div");
      headRow.className = "field-label-row";
      headRow.innerHTML = `<label for="selectedElValueInput">${escapeHtml(labelText)}</label>
        <div class="field-tools">
          ${sel.irField === "title" ? `<button class="mini-pill-btn" id="elWrapAccentBtn" type="button" title="선택 영역을 *강조*로 감싸기">*강조*</button>` : ""}
          <span class="char-counter" id="elCharCounter">${String(currentVal).length}자</span>
        </div>`;
      fieldsWrap.appendChild(headRow);

      const isMultiline =
        String(currentVal).length > 36 ||
        String(currentVal).includes("\n") ||
        /body|detail|title|subtitle/i.test(sel.irField);
      const input = document.createElement(isMultiline ? "textarea" : "input");
      input.id = "selectedElValueInput";
      input.dataset.primId = sel.primId;
      if (isMultiline) input.rows = 4;
      else input.type = "text";
      input.value = String(currentVal);

      input.addEventListener("blur", () => resetTypingUndoGroup());
      input.addEventListener("input", () => {
        pushTypingSnapshot(`el:${state.activeSlideIndex}:${sel.irField}`);
        setIrFieldValue(slide, sel.irField, input.value);
        const cnt = $("elCharCounter");
        if (cnt) cnt.textContent = `${input.value.length}자`;
        callbacks.onDeckMutated({ keepSelection: true });
      });

      fieldsWrap.appendChild(input);
      const wrapBtn = $("elWrapAccentBtn");
      if (wrapBtn) {
        wrapBtn.addEventListener("click", () => wrapSelectionAccent(input));
      }
    }
  } else if (isEditingSameEl) {
    const currentVal = getIrFieldValue(slide, sel.irField);
    if (forceSync && currentVal !== undefined && currentVal !== null) {
      activeInput.value = String(currentVal);
    }
  }

  // Element PPTX Motion Inspector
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
    <div class="motion-sliders${motion.preset === "none" ? " is-disabled" : ""}">
      <div class="slider-row">
        <span class="slider-label">지연 (Delay)</span>
        <input id="elAnimDelayRange" type="range" min="0" max="1500" step="20" value="${motion.delayMs}" ${motion.preset === "none" ? "disabled" : ""}/>
        <span class="slider-val" id="elAnimDelayVal">${motion.delayMs}ms</span>
      </div>
      <div class="slider-row">
        <span class="slider-label">길이 (Dur)</span>
        <input id="elAnimDurRange" type="range" min="180" max="1200" step="20" value="${motion.durMs}" ${motion.preset === "none" ? "disabled" : ""}/>
        <span class="slider-val" id="elAnimDurVal">${motion.durMs}ms</span>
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
  });
  delayEl?.addEventListener("change", () => {
    pushUndoSnapshot();
    writeElementMotionOverride(slide, sel, { delayMs: Number(delayEl.value) });
    callbacks.onDeckMutated({ keepSelection: true });
  });
  durEl?.addEventListener("input", () => {
    if ($("elAnimDurVal")) $("elAnimDurVal").textContent = `${durEl.value}ms`;
  });
  durEl?.addEventListener("change", () => {
    pushUndoSnapshot();
    writeElementMotionOverride(slide, sel, { durMs: Number(durEl.value) });
    callbacks.onDeckMutated({ keepSelection: true });
  });
  $("elPlayMotionBtn")?.addEventListener("click", () => playStageMotion());
}
