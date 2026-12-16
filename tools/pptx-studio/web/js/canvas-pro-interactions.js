/** Unified Pro Canvas Direct-Manipulation Engine: archetype (elementOverrides) + custom elements drag/8-handle resize, rotation handle (Shift 15° snap), marquee multi-select + group drag, redline distance guides, Ctrl+C/V/D clipboard, Ctrl+Wheel zoom & Space+Drag pan. */
import { selectElementNode, setIrFieldValue, syncSelectionOverlay } from "./selection.js";
import { getStageDimensions, stepZoom } from "./stage.js";
import { $, showToast, state } from "./state.js";
import { pushUndoSnapshot } from "./undo.js";

const PX_PER_IN = 115.2;
const SAFE_PX = 0.72 * PX_PER_IN;
const SNAP_THRESHOLD_PX = 7;

let clipboardStyle = null;
let clipboardElement = null;
let rulersVisible = false;
let spacePanning = false;
const multiSelectedIds = new Set();

function getDimsPx() {
  const d = getStageDimensions();
  return { wPx: d.wPx || 1536, hPx: d.hPx || 864, wIn: d.wIn || 13.333, hIn: d.hIn || 7.5 };
}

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

function commitElementGeometry(slide, primId, irField, patch) {
  if (!slide) return false;
  const ce = getCustomElementByIrField(slide, irField);
  if (ce) {
    if (patch.x !== undefined) ce.x = Number(patch.x.toFixed(3));
    if (patch.y !== undefined) ce.y = Number(patch.y.toFixed(3));
    if (patch.w !== undefined) ce.w = Number(patch.w.toFixed(3));
    if (patch.h !== undefined) ce.h = Number(patch.h.toFixed(3));
    if (patch.rot !== undefined) ce.rot = Number(patch.rot.toFixed(1));
    return true;
  }
  if (!primId) return false;
  if (!slide.elementOverrides || typeof slide.elementOverrides !== "object") {
    slide.elementOverrides = {};
  }
  const prev = slide.elementOverrides[primId] ?? {};
  const next = { ...prev };
  if (patch.x !== undefined) next.x = Number(patch.x.toFixed(3));
  if (patch.y !== undefined) next.y = Number(patch.y.toFixed(3));
  if (patch.w !== undefined) next.w = Number(patch.w.toFixed(3));
  if (patch.h !== undefined) next.h = Number(patch.h.toFixed(3));
  if (patch.rot !== undefined) next.rot = Number(patch.rot.toFixed(1));
  slide.elementOverrides[primId] = next;
  return true;
}

function getStageScale() {
  const board = $("canvasStageBoard");
  if (!board) return 1;
  const { wPx } = getDimsPx();
  const rect = board.getBoundingClientRect();
  return rect.width > 0 ? rect.width / wPx : 1;
}

function ensureOverlayGuides() {
  const overlay = $("selectionOverlay") ?? $("canvasStageBoard");
  if (!overlay) return { gx: null, gy: null, mpX: null, mpY: null, rotHud: null, marquee: null };
  const ensureEl = (id, cls) => {
    let el = document.getElementById(id);
    if (!el) {
      el = document.createElement("div");
      el.id = id;
      el.className = cls;
      overlay.appendChild(el);
    }
    return el;
  };
  return {
    gx: ensureEl("psSnapGuideX", "ps-snap-guide-x"),
    gy: ensureEl("psSnapGuideY", "ps-snap-guide-y"),
    mpX: ensureEl("psMeasurePillX", "ps-measure-pill"),
    mpY: ensureEl("psMeasurePillY", "ps-measure-pill"),
    rotHud: ensureEl("psRotHud", "ps-rot-hud"),
    marquee: ensureEl("psMarqueeBox", "ps-marquee-box"),
  };
}

function hideSnapGuides() {
  for (const id of ["psSnapGuideX", "psSnapGuideY", "psMeasurePillX", "psMeasurePillY", "psRotHud"]) {
    const el = document.getElementById(id);
    if (el) el.style.display = "none";
  }
}

function computeMagneticSnap(left, top, width, height, ignorePrimIds) {
  const { wPx, hPx } = getDimsPx();
  const ignoreSet = ignorePrimIds instanceof Set ? ignorePrimIds : new Set([ignorePrimIds]);
  const xTargets = [SAFE_PX, wPx / 2, wPx - SAFE_PX];
  const yTargets = [SAFE_PX, hPx / 2, hPx - SAFE_PX];
  const host = $("slideHost");
  if (host) {
    for (const other of host.querySelectorAll(".ps-el[data-selectable=\"true\"]")) {
      if (ignoreSet.has(other.dataset.primId)) continue;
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
    left: Math.max(0, Math.min(wPx - Math.min(width, wPx), snapX)),
    top: Math.max(0, Math.min(hPx - Math.min(height, hPx), snapY)),
    guideX,
    guideY,
  };
}

function showSnapGuides(guideX, guideY, box = null) {
  const { gx, gy, mpX, mpY } = ensureOverlayGuides();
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
  if (box && mpX && mpY) {
    const leftIn = (box.left / PX_PER_IN).toFixed(2);
    const topIn = (box.top / PX_PER_IN).toFixed(2);
    mpX.textContent = `X ${leftIn}"`;
    mpX.style.left = `${Math.max(4, box.left / 2 - 22)}px`;
    mpX.style.top = `${Math.max(4, box.top + box.height / 2 - 10)}px`;
    mpX.style.display = "block";
    mpY.textContent = `Y ${topIn}"`;
    mpY.style.left = `${Math.max(4, box.left + box.width / 2 - 22)}px`;
    mpY.style.top = `${Math.max(4, box.top / 2 - 10)}px`;
    mpY.style.display = "block";
  }
}

function syncMultiSelectionStyles() {
  const host = $("slideHost");
  if (!host) return;
  for (const el of host.querySelectorAll(".ps-el")) {
    const primId = el.dataset.primId || "";
    const irField = el.getAttribute("data-ir-field") || "";
    const ceId = irField.startsWith("custom:") ? irField.slice(7) : "";
    const selected = multiSelectedIds.has(primId) || (ceId && multiSelectedIds.has(ceId));
    el.classList.toggle("is-multi-selected", Boolean(selected));
  }
}

function applyTextToIrField(slide, irField, nextText) {
  if (!slide || !irField) return false;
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
    if (state.view !== "editor" || ev.button !== 0) return;

    // Spacebar + drag viewport panning
    const wrap = $("stageCanvasWrap");
    if (spacePanning && wrap && wrap.contains(ev.target)) {
      ev.preventDefault();
      wrap.classList.add("panning");
      const startX = ev.clientX;
      const startY = ev.clientY;
      const origScrollL = wrap.scrollLeft;
      const origScrollT = wrap.scrollTop;
      const onMove = (mv) => {
        wrap.scrollLeft = origScrollL - (mv.clientX - startX);
        wrap.scrollTop = origScrollT - (mv.clientY - startY);
      };
      const onUp = () => {
        wrap.classList.remove("panning");
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerup", onUp);
      };
      window.addEventListener("pointermove", onMove);
      window.addEventListener("pointerup", onUp);
      return;
    }

    // Rotation handle (.sel-rot-handle) — works for BOTH archetype primitives and custom elements
    const rotHandle = ev.target?.closest?.(".sel-rot-handle");
    if (rotHandle) {
      const sel = state.selectedElement;
      const slide = getActiveSlide();
      const host = $("slideHost");
      const el = sel ? host?.querySelector(`[data-prim-id="${CSS.escape(sel.primId)}"]`) : null;
      if (!sel || !slide || !el) return;

      ev.preventDefault();
      ev.stopPropagation();
      const rect = el.getBoundingClientRect();
      const cx = rect.left + rect.width / 2;
      const cy = rect.top + rect.height / 2;
      const { rotHud } = ensureOverlayGuides();
      let deg = 0;
      let rotated = false;

      const onMove = (mv) => {
        const rad = Math.atan2(mv.clientY - cy, mv.clientX - cx);
        let nextDeg = Math.round(((rad * 180) / Math.PI + 90 + 360) % 360);
        if (mv.shiftKey) nextDeg = Math.round(nextDeg / 15) * 15;
        deg = nextDeg % 360;
        rotated = true;
        el.style.transform = `rotate(${deg}deg)`;
        const box = {
          left: parseFloat(el.style.left) || 0,
          top: parseFloat(el.style.top) || 0,
          width: parseFloat(el.style.width) || 120,
        };
        if (rotHud) {
          rotHud.textContent = `${deg}°`;
          rotHud.style.left = `${box.left + box.width / 2 - 20}px`;
          rotHud.style.top = `${Math.max(4, box.top - 64)}px`;
          rotHud.style.display = "block";
        }
      };

      const onUp = () => {
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerup", onUp);
        hideSnapGuides();
        if (!rotated) return;
        pushUndoSnapshot();
        commitElementGeometry(slide, sel.primId, sel.irField, { rot: deg });
        notifyDeckMutated(true);
        showToast(`회전 (${deg}°) 저장됨`);
      };

      window.addEventListener("pointermove", onMove);
      window.addEventListener("pointerup", onUp);
      return;
    }

    // 8-handle resize — unified for BOTH archetype primitives (elementOverrides) and custom elements
    const handle = ev.target?.closest?.(".sel-handle");
    if (handle) {
      const sel = state.selectedElement;
      const slide = getActiveSlide();
      const host = $("slideHost");
      const el = sel ? host?.querySelector(`[data-prim-id="${CSS.escape(sel.primId)}"]`) : null;
      if (!sel || !slide || !el) return;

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
        showSnapGuides(null, null, { left: curL, top: curT, width: curW, height: curH });
        syncSelectionOverlay();
      };

      const onUp = () => {
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerup", onUp);
        hideSnapGuides();
        if (Math.abs(curL - origL) < 1 && Math.abs(curT - origT) < 1 && Math.abs(curW - origW) < 1 && Math.abs(curH - origH) < 1) {
          return;
        }
        pushUndoSnapshot();
        const wIn = curW / PX_PER_IN;
        const hIn = curH / PX_PER_IN;
        commitElementGeometry(slide, sel.primId, sel.irField, {
          x: curL / PX_PER_IN,
          y: curT / PX_PER_IN,
          w: wIn,
          h: hIn,
        });
        notifyDeckMutated(true);
        showToast(`크기 조정 (${wIn.toFixed(2)}in x ${hIn.toFixed(2)}in) 저장됨`);
      };

      window.addEventListener("pointermove", onMove);
      window.addEventListener("pointerup", onUp);
      return;
    }

    // Marquee rubber-band multi-select when dragging empty stage background
    const el = ev.target?.closest?.(".ps-el[data-selectable=\"true\"]");
    const host = $("slideHost");
    if (!el && host && host.contains(ev.target) && !ev.target?.closest?.(".ps-comment-pin")) {
      const board = $("canvasStageBoard");
      if (!board) return;
      const scale = getStageScale();
      const boardRect = board.getBoundingClientRect();
      const startX = (ev.clientX - boardRect.left) / scale;
      const startY = (ev.clientY - boardRect.top) / scale;
      const { marquee } = ensureOverlayGuides();
      let draggingMarquee = false;

      const onMove = (mv) => {
        const curX = (mv.clientX - boardRect.left) / scale;
        const curY = (mv.clientY - boardRect.top) / scale;
        if (!draggingMarquee && Math.hypot(curX - startX, curY - startY) < 6) return;
        draggingMarquee = true;
        const rx = Math.min(startX, curX);
        const ry = Math.min(startY, curY);
        const rw = Math.abs(curX - startX);
        const rh = Math.abs(curY - startY);
        if (marquee) {
          marquee.style.left = `${rx.toFixed(1)}px`;
          marquee.style.top = `${ry.toFixed(1)}px`;
          marquee.style.width = `${rw.toFixed(1)}px`;
          marquee.style.height = `${rh.toFixed(1)}px`;
          marquee.style.display = "block";
        }
        multiSelectedIds.clear();
        for (const node of host.querySelectorAll(".ps-el[data-selectable=\"true\"]")) {
          const nl = parseFloat(node.style.left) || 0;
          const nt = parseFloat(node.style.top) || 0;
          const nw = parseFloat(node.style.width) || 0;
          const nh = parseFloat(node.style.height) || 0;
          const intersects = nl < rx + rw && nl + nw > rx && nt < ry + rh && nt + nh > ry;
          if (intersects && node.dataset.primId) {
            multiSelectedIds.add(node.dataset.primId);
          }
        }
        syncMultiSelectionStyles();
      };

      const onUp = () => {
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerup", onUp);
        if (marquee) marquee.style.display = "none";
        if (draggingMarquee && multiSelectedIds.size > 0) {
          const firstId = [...multiSelectedIds][0];
          const firstNode = host.querySelector(`[data-prim-id="${CSS.escape(firstId)}"]`);
          if (firstNode) selectElementNode(firstNode);
          showToast(`마키 다중 선택: ${multiSelectedIds.size}개 요소`);
        }
      };

      window.addEventListener("pointermove", onMove);
      window.addEventListener("pointerup", onUp);
      return;
    }

    if (!el || el.isContentEditable) return;
    const primId = el.dataset.primId || "";
    const irField = el.getAttribute("data-ir-field") || "";

    if (ev.shiftKey && primId) {
      if (multiSelectedIds.has(primId)) multiSelectedIds.delete(primId);
      else multiSelectedIds.add(primId);
      syncMultiSelectionStyles();
      showToast(`멀티 선택: ${multiSelectedIds.size}개 요소`);
      return;
    }

    if (!multiSelectedIds.has(primId) && multiSelectedIds.size > 0) {
      multiSelectedIds.clear();
      syncMultiSelectionStyles();
    }

    const slide = getActiveSlide();
    if (!slide) return;
    if (el.tagName === "IMG") ev.preventDefault();

    // Unified pointer drag (supports single archetype primitive, custom element, OR multi-selected group)
    const dragNodes = multiSelectedIds.size > 1 && multiSelectedIds.has(primId) && host
      ? [...multiSelectedIds].map((id) => host.querySelector(`[data-prim-id="${CSS.escape(id)}"]`)).filter(Boolean)
      : [el];
    const ignoreIds = new Set(dragNodes.map((n) => n.dataset.primId));
    const origins = dragNodes.map((n) => ({
      node: n,
      primId: n.dataset.primId || "",
      irField: n.getAttribute("data-ir-field") || "",
      origL: parseFloat(n.style.left) || 0,
      origT: parseFloat(n.style.top) || 0,
      w: parseFloat(n.style.width) || 120,
      h: parseFloat(n.style.height) || 60,
    }));

    const scale = getStageScale();
    const startX = ev.clientX;
    const startY = ev.clientY;
    const lead = origins[0];
    let moved = false;
    let deltaX = 0;
    let deltaY = 0;

    const onMove = (mv) => {
      const dx = (mv.clientX - startX) / scale;
      const dy = (mv.clientY - startY) / scale;
      if (!moved && Math.hypot(dx, dy) < 4) return;
      moved = true;
      const snapped = computeMagneticSnap(lead.origL + dx, lead.origT + dy, lead.w, lead.h, ignoreIds);
      deltaX = snapped.left - lead.origL;
      deltaY = snapped.top - lead.origT;
      for (const item of origins) {
        item.node.style.left = `${(item.origL + deltaX).toFixed(1)}px`;
        item.node.style.top = `${(item.origT + deltaY).toFixed(1)}px`;
      }
      showSnapGuides(snapped.guideX, snapped.guideY, {
        left: snapped.left,
        top: snapped.top,
        width: lead.w,
        height: lead.h,
      });
      syncSelectionOverlay();
    };

    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
      hideSnapGuides();
      if (!moved) return;
      selectElementNode(lead.node);
      pushUndoSnapshot();
      for (const item of origins) {
        commitElementGeometry(slide, item.primId, item.irField, {
          x: (item.origL + deltaX) / PX_PER_IN,
          y: (item.origT + deltaY) / PX_PER_IN,
        });
      }
      notifyDeckMutated(true);
      if (origins.length > 1) {
        showToast(`그룹 이동 (${origins.length}개 요소) 저장됨`);
      } else {
        const nx = ((lead.origL + deltaX) / PX_PER_IN).toFixed(2);
        const ny = ((lead.origT + deltaY) / PX_PER_IN).toFixed(2);
        showToast(`위치 이동 (${nx}in, ${ny}in) 스냅 저장됨`);
      }
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
  });
}

function alignCustomElements(slide, mode, fallbackCe) {
  const list = (slide?.customElements ?? []).filter((c) => multiSelectedIds.has(c.id));
  const targets = list.length >= 2 ? list : (fallbackCe ? [fallbackCe] : []);
  if (targets.length === 0) return;
  const { wIn, hIn } = getDimsPx();
  pushUndoSnapshot();
  const minX = Math.min(...targets.map((t) => Number(t.x ?? 1)));
  const maxR = Math.max(...targets.map((t) => Number(t.x ?? 1) + Number(t.w ?? 2)));
  const midX = targets.length === 1 ? wIn / 2 : (minX + maxR) / 2;
  const midY = targets.length === 1 ? hIn / 2 : targets.reduce((s, t) => s + Number(t.y ?? 1) + Number(t.h ?? 1) / 2, 0) / targets.length;

  if (mode === "left") targets.forEach((t) => { t.x = Number((targets.length === 1 ? 0.72 : minX).toFixed(3)); });
  if (mode === "right") targets.forEach((t) => { t.x = Number(((targets.length === 1 ? wIn - 0.72 : maxR) - Number(t.w ?? 2)).toFixed(3)); });
  if (mode === "centerX") targets.forEach((t) => { t.x = Number((midX - Number(t.w ?? 2) / 2).toFixed(3)); });
  if (mode === "centerY") targets.forEach((t) => { t.y = Number((midY - Number(t.h ?? 1) / 2).toFixed(3)); });
  if (mode === "distributeX" && targets.length >= 3) {
    const sorted = [...targets].sort((a, b) => Number(a.x ?? 0) - Number(b.x ?? 0));
    const first = sorted[0];
    const last = sorted[sorted.length - 1];
    const span = Number(last.x) - Number(first.x);
    const step = span / (sorted.length - 1);
    sorted.forEach((t, i) => { t.x = Number((Number(first.x) + step * i).toFixed(3)); });
  }
  if (mode === "distributeY" && targets.length >= 3) {
    const sorted = [...targets].sort((a, b) => Number(a.y ?? 0) - Number(b.y ?? 0));
    const first = sorted[0];
    const last = sorted[sorted.length - 1];
    const span = Number(last.y) - Number(first.y);
    const step = span / (sorted.length - 1);
    sorted.forEach((t, i) => { t.y = Number((Number(first.y) + step * i).toFixed(3)); });
  }
  notifyDeckMutated(true);
  showToast(`정렬/분배 (${mode}) 적용됨`);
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

    if (ev.code === "Space" && !spacePanning) {
      spacePanning = true;
      $("stageCanvasWrap")?.classList.add("pan-ready");
      return;
    }

    // Ctrl+C / Ctrl+V / Ctrl+D for custom elements
    const mod = ev.ctrlKey || ev.metaKey;
    if (mod && ev.key.toLowerCase() === "c") {
      const sel = state.selectedElement;
      const slide = getActiveSlide();
      const ce = sel ? getCustomElementByIrField(slide, sel.irField) : null;
      if (ce) {
        clipboardElement = structuredClone(ce);
        showToast("요소를 클립보드에 복사했습니다.");
      }
      return;
    }
    if (mod && ev.key.toLowerCase() === "v" && clipboardElement) {
      const slide = getActiveSlide();
      if (slide) {
        ev.preventDefault();
        pushUndoSnapshot();
        const clone = {
          ...structuredClone(clipboardElement),
          id: `ce-${Date.now()}-${Math.random().toString(36).slice(2, 5)}`,
          x: Number((Number(clipboardElement.x ?? 1) + 0.25).toFixed(3)),
          y: Number((Number(clipboardElement.y ?? 1) + 0.25).toFixed(3)),
        };
        if (!Array.isArray(slide.customElements)) slide.customElements = [];
        slide.customElements.push(clone);
        clipboardElement = clone;
        notifyDeckMutated(true);
        showToast("요소를 붙여넣었습니다.");
      }
      return;
    }
    if (mod && ev.key.toLowerCase() === "d") {
      const sel = state.selectedElement;
      const slide = getActiveSlide();
      const ce = sel ? getCustomElementByIrField(slide, sel.irField) : null;
      if (ce && slide) {
        ev.preventDefault();
        pushUndoSnapshot();
        const clone = {
          ...structuredClone(ce),
          id: `ce-${Date.now()}-${Math.random().toString(36).slice(2, 5)}`,
          x: Number((Number(ce.x ?? 1) + 0.25).toFixed(3)),
          y: Number((Number(ce.y ?? 1) + 0.25).toFixed(3)),
        };
        slide.customElements.push(clone);
        notifyDeckMutated(true);
        showToast("요소를 복제했습니다.");
      }
      return;
    }

    // Unified arrow micro-nudge (works on BOTH archetype elementOverrides AND custom elements)
    if (["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"].includes(ev.key)) {
      const sel = state.selectedElement;
      const slide = getActiveSlide();
      const host = $("slideHost");
      const el = sel ? host?.querySelector(`[data-prim-id="${CSS.escape(sel.primId)}"]`) : null;
      if (!sel || !slide || !el) return;
      ev.preventDefault();
      const { wIn, hIn } = getDimsPx();
      const stepPx = ev.shiftKey ? 10 : 2;
      const dxIn = (ev.key === "ArrowRight" ? stepPx : (ev.key === "ArrowLeft" ? -stepPx : 0)) / PX_PER_IN;
      const dyIn = (ev.key === "ArrowDown" ? stepPx : (ev.key === "ArrowUp" ? -stepPx : 0)) / PX_PER_IN;
      const curX = (parseFloat(el.style.left) || 0) / PX_PER_IN;
      const curY = (parseFloat(el.style.top) || 0) / PX_PER_IN;
      pushUndoSnapshot();
      commitElementGeometry(slide, sel.primId, sel.irField, {
        x: Math.max(0.05, Math.min(wIn - 0.5, curX + dxIn)),
        y: Math.max(0.05, Math.min(hIn - 0.3, curY + dyIn)),
      });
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

  document.addEventListener("keyup", (ev) => {
    if (ev.code === "Space" && spacePanning) {
      spacePanning = false;
      $("stageCanvasWrap")?.classList.remove("pan-ready", "panning");
    }
  });

  // Ctrl/Cmd + Wheel smooth zoom on stage viewport
  const wrap = $("stageCanvasWrap");
  wrap?.addEventListener("wheel", (ev) => {
    if (!ev.ctrlKey && !ev.metaKey) return;
    ev.preventDefault();
    stepZoom(ev.deltaY < 0 ? 1 : -1);
  }, { passive: false });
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
    const primId = target.dataset.primId || "";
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

    if (primId && slide?.elementOverrides?.[primId]) {
      actions.push(["이 요소 위치·스타일 오버라이드 초기화", () => {
        pushUndoSnapshot();
        delete slide.elementOverrides[primId];
        notifyDeckMutated(true);
        showToast("요소 오버라이드가 기본값으로 복원되었습니다.");
      }]);
    }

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
        ["복제 (Ctrl+D)", () => {
          pushUndoSnapshot();
          const clone = { ...structuredClone(ce), id: `ce-${Date.now()}`, x: Number((Number(ce.x ?? 1) + 0.3).toFixed(2)), y: Number((Number(ce.y ?? 1) + 0.3).toFixed(2)) };
          slide.customElements.push(clone);
          notifyDeckMutated(true);
          showToast("요소가 복제되었습니다.");
        }],
        ["삭제 (Delete)", () => {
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
      btn.style.cssText = "display:block;width:100%;text-align:left;padding:7px 10px;background:transparent;border:0;color:#F8FAFC;border-radius:6px;cursor:pointer;";
      btn.addEventListener("mouseenter", () => { btn.style.background = "#1E293B"; });
      btn.addEventListener("mouseleave", () => { btn.style.background = "transparent"; });
      btn.addEventListener("click", () => { menu.remove(); fn(); });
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
}
