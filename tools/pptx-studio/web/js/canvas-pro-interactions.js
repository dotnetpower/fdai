/** Browser direct-canvas pro interactions: 8-handle resize, pointer drag + magnetic snap guides, Shift+Click multi-select align/distribute, IR Z-order/duplicate/delete, nested IR inline edit, rulers/safe-margin, Format Painter, crash recovery (ULTRA-04). */
import { setIrFieldValue, syncSelectionOverlay } from "./selection.js";
import { $, showToast, state } from "./state.js";
import { pushUndoSnapshot } from "./undo.js";

const PX_PER_IN = 115.2;
const SLIDE_W_PX = 1536;
const SLIDE_H_PX = 864;
const SAFE_PX = 0.72 * PX_PER_IN;
const SNAP_THRESHOLD_PX = 7;

let clipboardStyle = null;
let rulersVisible = false;
const multiSelectedIds = new Set();

function notifyDeckMutated(keepSelection = true) {
  saveCrashRecoveryDraft();
  window.dispatchEvent(new CustomEvent("fdai:deck-mutated", { detail: { keepSelection, forceSync: true, rerenderStage: true } }));
}

function saveCrashRecoveryDraft() {
  if (!state.ir || !state.activeDeckId) return;
  try {
    localStorage.setItem(`fdai-pptx-draft:${state.activeDeckId}`, JSON.stringify({ savedAt: Date.now(), ir: state.ir }));
  } catch { /* quota ignore */ }
}

function getActiveSlide() {
  return state.ir?.slides?.[state.activeSlideIndex] ?? null;
}

function getCustomElementByIrField(slide, irField) {
  if (!slide || !irField || !irField.startsWith("custom:")) return null;
  const id = irField.slice(7);
  return (slide.customElements ?? []).find((c) => c.id === id) ?? null;
}

function getStageScale() {
  const board = $("canvasStageBoard");
  if (!board) return 1;
  const rect = board.getBoundingClientRect();
  return rect.width > 0 ? rect.width / SLIDE_W_PX : 1;
}

function ensureOverlayGuides() {
  const overlay = $("selectionOverlay") ?? $("canvasStageBoard");
  if (!overlay) return { gx: null, gy: null };
  let gx = document.getElementById("psSnapGuideX");
  let gy = document.getElementById("psSnapGuideY");
  if (!gx) {
    gx = document.createElement("div");
    gx.id = "psSnapGuideX";
    gx.className = "ps-snap-guide-x";
    overlay.appendChild(gx);
  }
  if (!gy) {
    gy = document.createElement("div");
    gy.id = "psSnapGuideY";
    gy.className = "ps-snap-guide-y";
    overlay.appendChild(gy);
  }
  return { gx, gy };
}

function hideSnapGuides() {
  const gx = document.getElementById("psSnapGuideX");
  const gy = document.getElementById("psSnapGuideY");
  if (gx) gx.style.display = "none";
  if (gy) gy.style.display = "none";
}

function computeMagneticSnap(left, top, width, height, ignorePrimId) {
  const xTargets = [SAFE_PX, SLIDE_W_PX / 2, SLIDE_W_PX - SAFE_PX];
  const yTargets = [SAFE_PX, SLIDE_H_PX / 2, SLIDE_H_PX - SAFE_PX];
  const host = $("slideHost");
  if (host) {
    for (const other of host.querySelectorAll(".ps-el[data-selectable=\"true\"]")) {
      if (other.dataset.primId === ignorePrimId) continue;
      const ox = parseFloat(other.style.left) || 0;
      const oy = parseFloat(other.style.top) || 0;
      const ow = parseFloat(other.style.width) || 0;
      const oh = parseFloat(other.style.height) || 0;
      xTargets.push(ox, ox + ow / 2, ox + ow);
      yTargets.push(oy, oy + oh / 2, oy + oh);
    }
  }

  let snapX = left;
  let guideX = null;
  const xAnchors = [
    { val: left, offset: 0 },
    { val: left + width / 2, offset: -width / 2 },
    { val: left + width, offset: -width },
  ];
  for (const a of xAnchors) {
    for (const t of xTargets) {
      if (Math.abs(a.val - t) <= SNAP_THRESHOLD_PX) {
        snapX = t + a.offset;
        guideX = t;
        break;
      }
    }
    if (guideX !== null) break;
  }

  let snapY = top;
  let guideY = null;
  const yAnchors = [
    { val: top, offset: 0 },
    { val: top + height / 2, offset: -height / 2 },
    { val: top + height, offset: -height },
  ];
  for (const a of yAnchors) {
    for (const t of yTargets) {
      if (Math.abs(a.val - t) <= SNAP_THRESHOLD_PX) {
        snapY = t + a.offset;
        guideY = t;
        break;
      }
    }
    if (guideY !== null) break;
  }

  return {
    left: Math.max(0, Math.min(SLIDE_W_PX - width, snapX)),
    top: Math.max(0, Math.min(SLIDE_H_PX - height, snapY)),
    guideX,
    guideY,
  };
}

function showSnapGuides(guideX, guideY) {
  const { gx, gy } = ensureOverlayGuides();
  if (gx) {
    if (guideX !== null) {
      gx.style.left = `${guideX}px`;
      gx.style.display = "block";
    } else {
      gx.style.display = "none";
    }
  }
  if (gy) {
    if (guideY !== null) {
      gy.style.top = `${guideY}px`;
      gy.style.display = "block";
    } else {
      gy.style.display = "none";
    }
  }
}

function syncMultiSelectionStyles() {
  const host = $("slideHost");
  if (!host) return;
  for (const el of host.querySelectorAll(".ps-el")) {
    const irField = el.getAttribute("data-ir-field") || "";
    const id = irField.startsWith("custom:") ? irField.slice(7) : "";
    el.classList.toggle("is-multi-selected", Boolean(id) && multiSelectedIds.has(id));
  }
}

function applyTextToIrField(slide, irField, nextText) {
  if (!slide || !irField || irField === "readonly") return false;
  if (irField.startsWith("custom:")) {
    const ce = getCustomElementByIrField(slide, irField);
    if (!ce) return false;
    ce.text = nextText;
    return true;
  }
  return setIrFieldValue(slide, irField, nextText);
}

function wireInlineTextEdit() {
  document.addEventListener("dblclick", (ev) => {
    const el = ev.target?.closest?.(".ps-el.ps-text, .ps-el.ps-shape");
    if (!el || state.view !== "editor") return;
    const irField = el.getAttribute("data-ir-field") || "";
    el.setAttribute("contenteditable", "true");
    el.focus();
    const finish = () => {
      el.removeAttribute("contenteditable");
      el.removeEventListener("blur", finish);
      const slide = getActiveSlide();
      const nextText = (el.innerText ?? el.textContent ?? "").trim();
      if (slide && irField) {
        pushUndoSnapshot();
        if (applyTextToIrField(slide, irField, nextText)) {
          notifyDeckMutated(true);
          showToast("텍스트 편집이 슬라이드 IR에 저장되었습니다.");
          return;
        }
      }
      saveCrashRecoveryDraft();
      showToast("텍스트 편집이 반영되었습니다.");
    };
    el.addEventListener("blur", finish);
  });
}

function wirePointerDragAndResize() {
  document.addEventListener("pointerdown", (ev) => {
    if (state.view !== "editor") return;
    const handle = ev.target?.closest?.(".sel-handle");
    if (handle) {
      const sel = state.selectedElement;
      const slide = getActiveSlide();
      const ce = sel ? getCustomElementByIrField(slide, sel.irField) : null;
      const host = $("slideHost");
      const el = sel ? host?.querySelector(`[data-prim-id="${CSS.escape(sel.primId)}"]`) : null;
      if (!ce || !el) return;

      ev.preventDefault();
      ev.stopPropagation();
      const dirs = ["nw", "ne", "sw", "se", "n", "s", "e", "w"];
      const dir = dirs.find((d) => handle.classList.contains(d)) ?? "se";
      const scale = getStageScale();
      const startX = ev.clientX;
      const startY = ev.clientY;
      const origL = parseFloat(el.style.left) || 0;
      const origT = parseFloat(el.style.top) || 0;
      const origW = parseFloat(el.style.width) || 120;
      const origH = parseFloat(el.style.height) || 60;
      let curL = origL;
      let curT = origT;
      let curW = origW;
      let curH = origH;

      const onMove = (mv) => {
        const dx = (mv.clientX - startX) / scale;
        const dy = (mv.clientY - startY) / scale;
        curL = origL;
        curT = origT;
        curW = origW;
        curH = origH;
        if (dir.includes("e")) curW = Math.max(40, origW + dx);
        if (dir.includes("s")) curH = Math.max(28, origH + dy);
        if (dir.includes("w")) {
          const nw = Math.max(40, origW - dx);
          curL = origL + (origW - nw);
          curW = nw;
        }
        if (dir.includes("n")) {
          const nh = Math.max(28, origH - dy);
          curT = origT + (origH - nh);
          curH = nh;
        }
        el.style.left = `${curL.toFixed(1)}px`;
        el.style.top = `${curT.toFixed(1)}px`;
        el.style.width = `${curW.toFixed(1)}px`;
        el.style.height = `${curH.toFixed(1)}px`;
        syncSelectionOverlay();
      };

      const onUp = () => {
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerup", onUp);
        if (Math.abs(curL - origL) < 1 && Math.abs(curT - origT) < 1 && Math.abs(curW - origW) < 1 && Math.abs(curH - origH) < 1) {
          return;
        }
        pushUndoSnapshot();
        ce.x = Number((curL / PX_PER_IN).toFixed(3));
        ce.y = Number((curT / PX_PER_IN).toFixed(3));
        ce.w = Number((curW / PX_PER_IN).toFixed(3));
        ce.h = Number((curH / PX_PER_IN).toFixed(3));
        notifyDeckMutated(true);
        showToast(`크기 조정 (${ce.w}in x ${ce.h}in) 저장됨`);
      };

      window.addEventListener("pointermove", onMove);
      window.addEventListener("pointerup", onUp);
      return;
    }

    const el = ev.target?.closest?.(".ps-el[data-selectable=\"true\"]");
    if (!el || ev.button !== 0 || el.isContentEditable) return;
    const irField = el.getAttribute("data-ir-field") || "";
    if (!irField.startsWith("custom:")) {
      if (!ev.shiftKey && multiSelectedIds.size > 0) {
        multiSelectedIds.clear();
        syncMultiSelectionStyles();
      }
      return;
    }

    const ceId = irField.slice(7);
    if (ev.shiftKey) {
      if (multiSelectedIds.has(ceId)) multiSelectedIds.delete(ceId);
      else multiSelectedIds.add(ceId);
      syncMultiSelectionStyles();
      showToast(`멀티 선택: ${multiSelectedIds.size}개 요소`);
      return;
    }

    const slide = getActiveSlide();
    const ce = getCustomElementByIrField(slide, irField);
    if (!ce) return;

    const scale = getStageScale();
    const startX = ev.clientX;
    const startY = ev.clientY;
    const origL = parseFloat(el.style.left) || 0;
    const origT = parseFloat(el.style.top) || 0;
    const w = parseFloat(el.style.width) || 120;
    const h = parseFloat(el.style.height) || 60;
    let moved = false;
    let curL = origL;
    let curT = origT;

    const onMove = (mv) => {
      const dx = (mv.clientX - startX) / scale;
      const dy = (mv.clientY - startY) / scale;
      if (!moved && Math.hypot(dx, dy) < 4) return;
      moved = true;
      const snapped = computeMagneticSnap(origL + dx, origT + dy, w, h, el.dataset.primId);
      curL = snapped.left;
      curT = snapped.top;
      el.style.left = `${curL.toFixed(1)}px`;
      el.style.top = `${curT.toFixed(1)}px`;
      showSnapGuides(snapped.guideX, snapped.guideY);
      syncSelectionOverlay();
    };

    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      hideSnapGuides();
      if (!moved) return;
      pushUndoSnapshot();
      ce.x = Number((curL / PX_PER_IN).toFixed(3));
      ce.y = Number((curT / PX_PER_IN).toFixed(3));
      notifyDeckMutated(true);
      showToast(`위치 이동 (${ce.x}in, ${ce.y}in) 스냅 저장됨`);
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  });
}

function alignCustomElements(slide, mode, fallbackCe) {
  const list = slide?.customElements ?? [];
  const targets = multiSelectedIds.size >= 2
    ? list.filter((c) => multiSelectedIds.has(c.id))
    : (fallbackCe ? [fallbackCe] : []);
  if (targets.length === 0) return false;

  pushUndoSnapshot();
  if (targets.length === 1) {
    const t = targets[0];
    if (mode === "left") t.x = 0.72;
    else if (mode === "centerX") t.x = Number(((13.333 - (Number(t.w) || 2)) / 2).toFixed(3));
    else if (mode === "right") t.x = Number((13.333 - 0.72 - (Number(t.w) || 2)).toFixed(3));
    else if (mode === "top") t.y = 0.72;
    else if (mode === "centerY") t.y = Number(((7.5 - (Number(t.h) || 1)) / 2).toFixed(3));
    else if (mode === "bottom") t.y = Number((7.5 - 0.72 - (Number(t.h) || 1)).toFixed(3));
  } else {
    const xs = targets.map((t) => Number(t.x) || 0);
    const ys = targets.map((t) => Number(t.y) || 0);
    const rs = targets.map((t) => (Number(t.x) || 0) + (Number(t.w) || 2));
    const bs = targets.map((t) => (Number(t.y) || 0) + (Number(t.h) || 1));
    const minX = Math.min(...xs);
    const maxR = Math.max(...rs);
    const minY = Math.min(...ys);
    const maxB = Math.max(...bs);
    const midX = (minX + maxR) / 2;
    const midY = (minY + maxB) / 2;

    if (mode === "left") targets.forEach((t) => { t.x = Number(minX.toFixed(3)); });
    else if (mode === "centerX") targets.forEach((t) => { t.x = Number((midX - (Number(t.w) || 2) / 2).toFixed(3)); });
    else if (mode === "right") targets.forEach((t) => { t.x = Number((maxR - (Number(t.w) || 2)).toFixed(3)); });
    else if (mode === "top") targets.forEach((t) => { t.y = Number(minY.toFixed(3)); });
    else if (mode === "centerY") targets.forEach((t) => { t.y = Number((midY - (Number(t.h) || 1) / 2).toFixed(3)); });
    else if (mode === "bottom") targets.forEach((t) => { t.y = Number((maxB - (Number(t.h) || 1)).toFixed(3)); });
    else if (mode === "distributeX" && targets.length >= 3) {
      const sorted = [...targets].sort((a, b) => (Number(a.x) || 0) - (Number(b.x) || 0));
      const first = Number(sorted[0].x) || 0;
      const last = Number(sorted[sorted.length - 1].x) || 0;
      const step = (last - first) / (sorted.length - 1);
      sorted.forEach((t, idx) => { t.x = Number((first + step * idx).toFixed(3)); });
    } else if (mode === "distributeY" && targets.length >= 3) {
      const sorted = [...targets].sort((a, b) => (Number(a.y) || 0) - (Number(b.y) || 0));
      const first = Number(sorted[0].y) || 0;
      const last = Number(sorted[sorted.length - 1].y) || 0;
      const step = (last - first) / (sorted.length - 1);
      sorted.forEach((t, idx) => { t.y = Number((first + step * idx).toFixed(3)); });
    }
  }
  notifyDeckMutated(true);
  return true;
}

function toggleSafeMarginOverlay(visible) {
  const board = $("canvasStageBoard");
  if (!board) return;
  let ov = document.getElementById("psSafeMarginOverlay");
  if (visible && !ov) {
    ov = document.createElement("div");
    ov.id = "psSafeMarginOverlay";
    ov.className = "ps-safe-margin-overlay";
    board.appendChild(ov);
  }
  if (ov) ov.style.display = visible ? "block" : "none";
}

function wireMicroNudgeAndShortcuts() {
  document.addEventListener("keydown", (ev) => {
    if (state.view !== "editor") return;
    const tag = document.activeElement?.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA" || document.activeElement?.isContentEditable) return;

    if (["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"].includes(ev.key)) {
      const sel = state.selectedElement;
      const slide = getActiveSlide();
      const ce = sel ? getCustomElementByIrField(slide, sel.irField) : null;
      if (!ce) return;
      ev.preventDefault();
      const stepPx = ev.shiftKey ? 10 : 2;
      const dxIn = (ev.key === "ArrowRight" ? stepPx : (ev.key === "ArrowLeft" ? -stepPx : 0)) / PX_PER_IN;
      const dyIn = (ev.key === "ArrowDown" ? stepPx : (ev.key === "ArrowUp" ? -stepPx : 0)) / PX_PER_IN;
      pushUndoSnapshot();
      ce.x = Number(Math.max(0.1, Math.min(12.8, (Number(ce.x) || 1) + dxIn)).toFixed(3));
      ce.y = Number(Math.max(0.1, Math.min(7.1, (Number(ce.y) || 1) + dyIn)).toFixed(3));
      notifyDeckMutated(true);
      return;
    }

    if ((ev.ctrlKey || ev.metaKey || ev.altKey) && ev.shiftKey && ev.key.toLowerCase() === "r") {
      ev.preventDefault();
      rulersVisible = !rulersVisible;
      document.body.classList.toggle("ps-rulers-on", rulersVisible);
      toggleSafeMarginOverlay(rulersVisible);
      showToast(rulersVisible ? "눈금자 및 안전 여백(0.72in) 표시" : "눈금자 숨김");
    }
  });
}

function wireContextMenu() {
  document.addEventListener("contextmenu", (ev) => {
    const target = ev.target?.closest?.(".ps-el");
    if (!target || state.view !== "editor") return;
    ev.preventDefault();
    document.getElementById("psProContextMenu")?.remove();
    const menu = document.createElement("div");
    menu.id = "psProContextMenu";
    menu.style.cssText = "position:fixed;z-index:9999;background:#0F172A;color:#F8FAFC;border:1px solid #334155;border-radius:8px;padding:4px;min-width:196px;box-shadow:0 12px 32px rgba(0,0,0,0.35);font-size:12px;";
    menu.style.left = `${Math.min(window.innerWidth - 210, ev.clientX)}px`;
    menu.style.top = `${Math.min(window.innerHeight - 320, ev.clientY)}px`;

    const irField = target.getAttribute("data-ir-field") || "";
    const slide = getActiveSlide();
    const ce = getCustomElementByIrField(slide, irField);

    const actions = [
      ["서식 복사 (Format Painter)", () => {
        const cs = getComputedStyle(target);
        clipboardStyle = { color: cs.color, backgroundColor: cs.backgroundColor, borderRadius: cs.borderRadius };
        showToast("서식이 복사되었습니다.");
      }],
      ["서식 붙여넣기", () => {
        if (!clipboardStyle) return;
        target.style.color = clipboardStyle.color;
        target.style.backgroundColor = clipboardStyle.backgroundColor;
        if (ce) {
          pushUndoSnapshot();
          ce.styleOverride = { ...clipboardStyle };
          notifyDeckMutated(true);
        }
        showToast("서식이 적용되었습니다.");
      }],
    ];

    if (ce && Array.isArray(slide?.customElements)) {
      actions.push(
        ["맨 앞으로 가져오기 (Z-Order)", () => {
          pushUndoSnapshot();
          slide.customElements = slide.customElements.filter((c) => c.id !== ce.id);
          slide.customElements.push(ce);
          notifyDeckMutated(true);
          showToast("요소를 맨 앞으로 이동했습니다.");
        }],
        ["맨 뒤로 보내기 (Z-Order)", () => {
          pushUndoSnapshot();
          slide.customElements = slide.customElements.filter((c) => c.id !== ce.id);
          slide.customElements.unshift(ce);
          notifyDeckMutated(true);
          showToast("요소를 맨 뒤로 이동했습니다.");
        }],
        ["좌측 정렬", () => alignCustomElements(slide, "left", ce)],
        ["수평 가운데 정렬", () => alignCustomElements(slide, "centerX", ce)],
        ["우측 정렬", () => alignCustomElements(slide, "right", ce)],
        ["수직 가운데 정렬", () => alignCustomElements(slide, "centerY", ce)],
      );
      if (multiSelectedIds.size >= 3) {
        actions.push(
          ["수평 균등 분배", () => alignCustomElements(slide, "distributeX", ce)],
          ["수직 균등 분배", () => alignCustomElements(slide, "distributeY", ce)],
        );
      }
      actions.push(
        ["요소 복제 (+0.25in)", () => {
          pushUndoSnapshot();
          const clone = JSON.parse(JSON.stringify(ce));
          clone.id = `el-${Date.now()}-${Math.floor(Math.random() * 1000)}`;
          clone.x = Number(Math.min(12.2, (Number(ce.x) || 1) + 0.25).toFixed(3));
          clone.y = Number(Math.min(6.6, (Number(ce.y) || 1) + 0.25).toFixed(3));
          slide.customElements.push(clone);
          notifyDeckMutated(false);
          showToast("요소가 복제되었습니다.");
        }],
        ["요소 삭제", () => {
          pushUndoSnapshot();
          slide.customElements = slide.customElements.filter((c) => c.id !== ce.id);
          multiSelectedIds.delete(ce.id);
          notifyDeckMutated(false);
          showToast("요소가 삭제되었습니다.");
        }],
      );
    }

    for (const [label, fn] of actions) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.textContent = label;
      btn.style.cssText = "display:block;width:100%;text-align:left;background:transparent;color:inherit;border:0;padding:7px 10px;border-radius:6px;cursor:pointer;";
      btn.addEventListener("click", () => { fn(); menu.remove(); });
      menu.appendChild(btn);
    }
    document.body.appendChild(menu);
    const close = () => { menu.remove(); document.removeEventListener("click", close); };
    setTimeout(() => document.addEventListener("click", close), 0);
  });
}

export function initCanvasProInteractions() {
  wireInlineTextEdit();
  wirePointerDragAndResize();
  wireMicroNudgeAndShortcuts();
  wireContextMenu();
  window.addEventListener("beforeunload", saveCrashRecoveryDraft);
}
