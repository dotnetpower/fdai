/**
 * Phase 1 Geometry, Aspect Ratio, Safe-Margin Guard, and Alignment/Distribution Studio.
 * - Dynamic aspect ratio selector (16:9, 4:3, A4 landscape, A4 portrait)
 * - Scrubbable X/Y/W/H numeric inputs with pointer-drag scrubbing & atomic Undo
 * - Aspect-ratio lock toggle
 * - 0.72" safe-margin violation check + 1-click Auto-Fix
 * - 8-way Align & Distribute toolbar (single element to slide bounds, or multi-element)
 */
import { $, escapeHtml, showToast, state } from "./state.js";
import { pushUndoSnapshot } from "./undo.js";

const ASPECT_DIMS = {
  "16:9": { w: 13.333, h: 7.5, label: "16:9 와이드스크린" },
  "4:3": { w: 10.0, h: 7.5, label: "4:3 클래식" },
  "16:10": { w: 10.0, h: 6.25, label: "16:10 와이드" },
  "A4-landscape": { w: 11.693, h: 8.268, label: "A4 가로 (인쇄)" },
  "A4-portrait": { w: 8.268, h: 11.693, label: "A4 세로 (보고서)" },
  "9:16": { w: 5.625, h: 10.0, label: "9:16 세로 모바일" },
};

const SAFE_MARGIN_IN = 0.72;
let aspectRatioLocked = false;

export function getSlideDims() {
  const raw = String(state.ir?.meta?.aspectRatio || "16:9").trim();
  if (ASPECT_DIMS[raw]) return ASPECT_DIMS[raw];
  const matchedKey = Object.keys(ASPECT_DIMS).find((k) => k.toLowerCase() === raw.toLowerCase());
  return matchedKey ? ASPECT_DIMS[matchedKey] : ASPECT_DIMS["16:9"];
}

export function getCustomElementBySelection(slide, sel) {
  if (!slide || !sel?.irField?.startsWith("custom:")) return null;
  const customId = sel.irField.slice(7);
  return (slide.customElements ?? []).find((c) => c.id === customId) ?? null;
}

export function getElementBox(slide, sel) {
  const customEl = getCustomElementBySelection(slide, sel);
  if (customEl) {
    return {
      x: Number(customEl.x ?? sel.x ?? 0),
      y: Number(customEl.y ?? sel.y ?? 0),
      w: Number(customEl.w ?? sel.w ?? 2),
      h: Number(customEl.h ?? sel.h ?? 1),
      editable: true,
      target: customEl,
    };
  }
  const ov = slide?.elementOverrides?.[sel?.primId];
  return {
    x: Number(ov?.x ?? sel?.x ?? 0),
    y: Number(ov?.y ?? sel?.y ?? 0),
    w: Number(ov?.w ?? sel?.w ?? 2),
    h: Number(ov?.h ?? sel?.h ?? 1),
    editable: false,
    target: null,
  };
}

export function checkSafeMarginViolation(box) {
  const dims = getSlideDims();
  const minX = SAFE_MARGIN_IN;
  const minY = 0.45;
  const maxX = dims.w - SAFE_MARGIN_IN;
  const maxY = dims.h - 0.42;
  const violations = [];
  if (box.x < minX - 0.02) violations.push("좌측 여백 침범");
  if (box.y < minY - 0.02) violations.push("상단 여백 침범");
  if (box.x + box.w > maxX + 0.02) violations.push("우측 여백 침범");
  if (box.y + box.h > maxY + 0.02) violations.push("하단 여백 침범");
  return { ok: violations.length === 0, violations, bounds: { minX, minY, maxX, maxY } };
}

function writeElementBox(slide, sel, nextBox, callbacks) {
  const customEl = getCustomElementBySelection(slide, sel);
  if (customEl) {
    customEl.x = Number(nextBox.x.toFixed(2));
    customEl.y = Number(nextBox.y.toFixed(2));
    customEl.w = Math.max(0.4, Number(nextBox.w.toFixed(2)));
    customEl.h = Math.max(0.3, Number(nextBox.h.toFixed(2)));
  } else {
    slide.elementOverrides = {
      ...(slide.elementOverrides ?? {}),
      [sel.primId]: {
        ...(slide.elementOverrides?.[sel.primId] ?? {}),
        x: Number(nextBox.x.toFixed(2)),
        y: Number(nextBox.y.toFixed(2)),
        w: Math.max(0.4, Number(nextBox.w.toFixed(2))),
        h: Math.max(0.3, Number(nextBox.h.toFixed(2))),
      },
    };
  }
  sel.x = String(Number(nextBox.x.toFixed(2)));
  sel.y = String(Number(nextBox.y.toFixed(2)));
  sel.w = String(Math.max(0.4, Number(nextBox.w.toFixed(2))));
  sel.h = String(Math.max(0.3, Number(nextBox.h.toFixed(2))));
  callbacks.onDeckMutated({ keepSelection: true, forceSync: false });
}

export function alignActiveSelection(mode, slide, sel, callbacks) {
  if (!slide || !sel) return;
  const dims = getSlideDims();
  const multi = (slide.customElements ?? []).filter(
    (c) => Array.isArray(state.multiSelectedIds) && state.multiSelectedIds.includes(c.id),
  );
  pushUndoSnapshot();

  if (multi.length >= 2) {
    const xs = multi.map((m) => Number(m.x ?? 0));
    const ys = multi.map((m) => Number(m.y ?? 0));
    const rights = multi.map((m) => Number(m.x ?? 0) + Number(m.w ?? 1));
    const bottoms = multi.map((m) => Number(m.y ?? 0) + Number(m.h ?? 1));
    const minX = Math.min(...xs);
    const maxR = Math.max(...rights);
    const minY = Math.min(...ys);
    const maxB = Math.max(...bottoms);

    if (mode === "left") multi.forEach((m) => { m.x = Number(minX.toFixed(2)); });
    else if (mode === "centerH") multi.forEach((m) => { m.x = Number(((minX + maxR) / 2 - m.w / 2).toFixed(2)); });
    else if (mode === "right") multi.forEach((m) => { m.x = Number((maxR - m.w).toFixed(2)); });
    else if (mode === "top") multi.forEach((m) => { m.y = Number(minY.toFixed(2)); });
    else if (mode === "middleV") multi.forEach((m) => { m.y = Number(((minY + maxB) / 2 - m.h / 2).toFixed(2)); });
    else if (mode === "bottom") multi.forEach((m) => { m.y = Number((maxB - m.h).toFixed(2)); });
    else if (mode === "distH" && multi.length >= 3) {
      const sorted = [...multi].sort((a, b) => a.x - b.x);
      const totalW = sorted.reduce((acc, m) => acc + m.w, 0);
      const gap = (maxR - minX - totalW) / (sorted.length - 1);
      let cursor = minX;
      sorted.forEach((m) => {
        m.x = Number(cursor.toFixed(2));
        cursor += m.w + gap;
      });
    } else if (mode === "distV" && multi.length >= 3) {
      const sorted = [...multi].sort((a, b) => a.y - b.y);
      const totalH = sorted.reduce((acc, m) => acc + m.h, 0);
      const gap = (maxB - minY - totalH) / (sorted.length - 1);
      let cursor = minY;
      sorted.forEach((m) => {
        m.y = Number(cursor.toFixed(2));
        cursor += m.h + gap;
      });
    }
    callbacks.onDeckMutated({ keepSelection: true, forceSync: true });
    showToast(`다중 요소 정렬 완료 (${multi.length}개)`);
    return;
  }

  const box = getElementBox(slide, sel);
  const next = { ...box };
  if (mode === "left") next.x = SAFE_MARGIN_IN;
  else if (mode === "centerH") next.x = (dims.w - box.w) / 2;
  else if (mode === "right") next.x = Math.max(SAFE_MARGIN_IN, dims.w - SAFE_MARGIN_IN - box.w);
  else if (mode === "top") next.y = 0.65;
  else if (mode === "middleV") next.y = (dims.h - box.h) / 2;
  else if (mode === "bottom") next.y = Math.max(0.65, dims.h - 0.55 - box.h);
  else if (mode === "distH") {
    next.x = SAFE_MARGIN_IN;
    next.w = dims.w - SAFE_MARGIN_IN * 2;
  } else if (mode === "distV") {
    next.y = 1.25;
    next.h = dims.h - 1.9;
  }
  writeElementBox(slide, sel, next, callbacks);
  renderGeometryControls(slide, sel, callbacks);
}

export function renderGeometryControls(slide, sel, callbacks) {
  const host = $("elGeomProHost");
  if (!host || !slide || !sel) return;

  const box = getElementBox(slide, sel);
  const margin = checkSafeMarginViolation(box);
  const ratio = box.h > 0 ? box.w / box.h : 1.5;

  // Keep legacy readouts synchronized for backward compatibility
  if ($("elGeomX")) $("elGeomX").textContent = `${box.x.toFixed(2)}"`;
  if ($("elGeomY")) $("elGeomY").textContent = `${box.y.toFixed(2)}"`;
  if ($("elGeomW")) $("elGeomW").textContent = `${box.w.toFixed(2)}"`;
  if ($("elGeomH")) $("elGeomH").textContent = `${box.h.toFixed(2)}"`;

  host.innerHTML = `<div class="rp-geom-grid">
      ${[
        { key: "x", label: "X", val: box.x },
        { key: "y", label: "Y", val: box.y },
        { key: "w", label: "W", val: box.w },
        { key: "h", label: "H", val: box.h },
      ]
        .map(
          (f) => `<div class="rp-scrub-field">
            <span class="rp-scrub-label" data-scrub-key="${escapeHtml(f.key)}" title="좌우 드래그로 값 조절">${escapeHtml(f.label)}</span>
            <input class="rp-scrub-input" id="rpGeom_${escapeHtml(f.key)}" data-geom-key="${escapeHtml(f.key)}" type="number" step="0.05" value="${escapeHtml(f.val.toFixed(2))}" aria-label="${escapeHtml(f.label)} 좌표(인치)"/>
          </div>`,
        )
        .join("")}
    </div>
    <div class="rp-geom-bar">
      <button class="btn xs subtle${aspectRatioLocked ? " toggle-active" : ""}" id="rpAspectLockBtn" type="button" title="가로·세로 비율 고정">${aspectRatioLocked ? "비율 고정됨" : "비율 고정"}</button>
      <span class="hint">${box.editable ? "직접 배치 가능" : "좌표 오버라이드 지원"}</span>
    </div>
    <div class="rp-align-bar" role="group" aria-label="요소 정렬 및 균등 배치">
      <button class="rp-align-btn" data-rp-align="left" type="button" title="좌측 안전 여백 맞춤">⇤</button>
      <button class="rp-align-btn" data-rp-align="centerH" type="button" title="가로 가운데 정렬">↔</button>
      <button class="rp-align-btn" data-rp-align="right" type="button" title="우측 안전 여백 맞춤">⇥</button>
      <button class="rp-align-btn" data-rp-align="top" type="button" title="상단 맞춤">⤒</button>
      <button class="rp-align-btn" data-rp-align="middleV" type="button" title="세로 가운데 정렬">↕</button>
      <button class="rp-align-btn" data-rp-align="bottom" type="button" title="하단 맞춤">⤓</button>
      <button class="rp-align-btn" data-rp-align="distH" type="button" title="가로 균등·가득 배치">⫴</button>
      <button class="rp-align-btn" data-rp-align="distV" type="button" title="세로 균등·가득 배치">☰</button>
    </div>
    ${
      !margin.ok
        ? `<div class="rp-margin-alert">
            <span><span class="rp-dot warn"></span> ${escapeHtml(margin.violations.join(", "))}</span>
            <button class="btn xs subtle" id="rpFixSafeMarginBtn" type="button">여백 맞춤</button>
          </div>`
        : ""
    }`;

  const commitChange = (key, rawVal, { pushHistory = true } = {}) => {
    const val = Number(rawVal);
    if (!Number.isFinite(val)) return;
    if (pushHistory) pushUndoSnapshot();
    const cur = getElementBox(slide, sel);
    const next = { ...cur, [key]: val };
    if (aspectRatioLocked && ratio > 0) {
      if (key === "w") next.h = Math.max(0.3, val / ratio);
      else if (key === "h") next.w = Math.max(0.4, val * ratio);
    }
    writeElementBox(slide, sel, next, callbacks);
    if ($("rpGeom_x")) $("rpGeom_x").value = next.x.toFixed(2);
    if ($("rpGeom_y")) $("rpGeom_y").value = next.y.toFixed(2);
    if ($("rpGeom_w")) $("rpGeom_w").value = next.w.toFixed(2);
    if ($("rpGeom_h")) $("rpGeom_h").value = next.h.toFixed(2);
  };

  host.querySelectorAll("[data-geom-key]").forEach((inp) => {
    inp.addEventListener("change", () => {
      commitChange(inp.dataset.geomKey, inp.value, { pushHistory: true });
      renderGeometryControls(slide, sel, callbacks);
    });
  });

  // Pointer-drag scrubbing on X/Y/W/H labels with single atomic Undo snapshot
  host.querySelectorAll("[data-scrub-key]").forEach((lbl) => {
    lbl.addEventListener("pointerdown", (e) => {
      e.preventDefault();
      const key = lbl.dataset.scrubKey;
      const startX = e.clientX;
      const startVal = getElementBox(slide, sel)[key];
      let pushed = false;
      lbl.setPointerCapture?.(e.pointerId);

      const onMove = (ev) => {
        const delta = (ev.clientX - startX) * 0.02;
        if (!pushed && Math.abs(delta) > 0.01) {
          pushUndoSnapshot();
          pushed = true;
        }
        commitChange(key, Math.max(key === "w" || key === "h" ? 0.4 : 0, startVal + delta), {
          pushHistory: false,
        });
      };
      const onUp = () => {
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerup", onUp);
        renderGeometryControls(slide, sel, callbacks);
      };
      window.addEventListener("pointermove", onMove);
      window.addEventListener("pointerup", onUp);
    });
  });

  host.querySelector("#rpAspectLockBtn")?.addEventListener("click", () => {
    aspectRatioLocked = !aspectRatioLocked;
    renderGeometryControls(slide, sel, callbacks);
  });

  host.querySelectorAll("[data-rp-align]").forEach((btn) => {
    btn.addEventListener("click", () => alignActiveSelection(btn.dataset.rpAlign, slide, sel, callbacks));
  });

  host.querySelector("#rpFixSafeMarginBtn")?.addEventListener("click", () => {
    pushUndoSnapshot();
    const cur = getElementBox(slide, sel);
    const { minX, minY, maxX, maxY } = margin.bounds;
    const nextW = Math.min(cur.w, maxX - minX);
    const nextH = Math.min(cur.h, maxY - minY);
    const nextX = Math.max(minX, Math.min(cur.x, maxX - nextW));
    const nextY = Math.max(minY, Math.min(cur.y, maxY - nextH));
    writeElementBox(slide, sel, { x: nextX, y: nextY, w: nextW, h: nextH }, callbacks);
    renderGeometryControls(slide, sel, callbacks);
    showToast("0.72인치 안전 여백에 맞추었습니다.");
  });
}

export function syncAspectRatioControl() {
  const sel = $("fieldAspectRatio");
  if (!sel || !state.ir) return;
  const cur = state.ir.meta?.aspectRatio || "16:9";
  if (sel.value !== cur) sel.value = cur;
}

export function wireAspectRatioControl(callbacks) {
  const sel = $("fieldAspectRatio");
  if (!sel) return;
  sel.addEventListener("change", () => {
    if (!state.ir) return;
    pushUndoSnapshot();
    state.ir.meta = { ...(state.ir.meta ?? {}), aspectRatio: sel.value };
    callbacks.onDeckMutated({ forceSync: true, rerenderStage: true });
    showToast(`슬라이드 비율 변경: ${ASPECT_DIMS[sel.value]?.label ?? sel.value}`);
  });
}
