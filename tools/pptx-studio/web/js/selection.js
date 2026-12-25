/** PPT-style direct element selection overlay & IR field path binding. */
import { $, markupToTitleRuns, state, titleRunsToMarkdown } from "./state.js";

function readLogicalBox(el) {
  return {
    left: parseFloat(el.style.left) || 0,
    top: parseFloat(el.style.top) || 0,
    width: parseFloat(el.style.width) || el.offsetWidth || 40,
    height: parseFloat(el.style.height) || el.offsetHeight || 24,
  };
}

function extractElementMeta(el) {
  return {
    primId: el.dataset.primId || "",
    name: el.dataset.name || "Element",
    kind: el.dataset.kind || "shape",
    irField: el.dataset.irField || "readonly",
    x: el.dataset.x || "0",
    y: el.dataset.y || "0",
    w: el.dataset.w || "0",
    h: el.dataset.h || "0",
    animPreset: el.dataset.animPreset || "none",
    animDelay: Number(el.dataset.animDelay ?? 0),
    animDur: Number(el.dataset.animDur ?? 450),
    morphKey: el.dataset.morphKey || "",
    mediaSrc: el.tagName === "IMG" ? (el.getAttribute("src") || "") : "",
    textPreview: (el.textContent || "").trim().slice(0, 140),
    rectPx: readLogicalBox(el),
  };
}

export function listSelectableElements() {
  const host = $("slideHost");
  if (!host) return [];
  return [...host.querySelectorAll('.ps-el[data-selectable="true"]')].map(extractElementMeta);
}

export function selectElementByPrimId(primId, callbacks) {
  const host = $("slideHost");
  if (!host || !primId) return false;
  const el = host.querySelector(`[data-prim-id="${CSS.escape(primId)}"]`);
  if (!el) return false;
  selectElementNode(el, callbacks);
  return true;
}

export function clearSelection(callbacks) {
  state.selectedElement = null;
  const activeBox = $("selActiveBox");
  if (activeBox) activeBox.style.display = "none";
  callbacks?.onSelectionChanged?.(null);
}

export function syncSelectionOverlay() {
  const activeBox = $("selActiveBox");
  const label = $("selLabel");
  if (!activeBox || !label) return;
  const sel = state.selectedElement;
  if (!sel) {
    activeBox.style.display = "none";
    return;
  }
  const host = $("slideHost");
  const el = host?.querySelector(`[data-prim-id="${CSS.escape(sel.primId)}"]`);
  if (!el) {
    activeBox.style.display = "none";
    return;
  }
  const box = readLogicalBox(el);
  sel.rectPx = box;
  activeBox.style.left = `${box.left}px`;
  activeBox.style.top = `${box.top}px`;
  activeBox.style.width = `${box.width}px`;
  activeBox.style.height = `${box.height}px`;
  activeBox.style.display = "block";
  label.textContent = `${sel.name} (${sel.kind})`;
}

export function selectElementNode(el, callbacks) {
  if (!el) {
    clearSelection(callbacks);
    return;
  }
  state.selectedElement = extractElementMeta(el);
  syncSelectionOverlay();
  callbacks?.onSelectionChanged?.(state.selectedElement);
}

export function cycleSelection(direction = 1, callbacks) {
  const host = $("slideHost");
  if (!host) return;
  const nodes = [...host.querySelectorAll('.ps-el[data-selectable="true"]')];
  if (nodes.length === 0) return;
  const curIdx = state.selectedElement
    ? nodes.findIndex((n) => n.dataset.primId === state.selectedElement.primId)
    : -1;
  const nextIdx = curIdx < 0 ? 0 : (curIdx + direction + nodes.length) % nodes.length;
  selectElementNode(nodes[nextIdx], callbacks);
}

/** Resolve dotted + indexed IR field path (e.g. "cards[0].title", "pillars[2]", "title"). */
function parsePathSegments(path) {
  const segs = [];
  const regex = /([a-zA-Z0-9_]+)|\[(\d+)\]/g;
  let m;
  while ((m = regex.exec(String(path ?? ""))) !== null) {
    segs.push(m[1] !== undefined ? m[1] : Number(m[2]));
  }
  return segs;
}

export function getIrFieldValue(slide, irField) {
  if (!slide || !irField || irField === "readonly" || irField === "media") return null;
  if (irField === "title") return titleRunsToMarkdown(slide.title ?? "");
  const segs = parsePathSegments(irField);
  let cur = slide;
  for (const seg of segs) {
    if (cur == null) return undefined;
    cur = cur[seg];
  }
  if (Array.isArray(cur)) return titleRunsToMarkdown(cur);
  return cur;
}

export function setIrFieldValue(slide, irField, nextValue) {
  if (!slide || !irField || irField === "readonly" || irField === "media") return false;
  if (irField === "title") {
    slide.title = markupToTitleRuns(nextValue);
    return true;
  }
  const segs = parsePathSegments(irField);
  if (segs.length === 0) return false;
  let cur = slide;
  for (let i = 0; i < segs.length - 1; i++) {
    if (cur == null || typeof cur !== "object") return false;
    cur = cur[segs[i]];
  }
  if (cur == null || typeof cur !== "object") return false;
  cur[segs[segs.length - 1]] = nextValue;
  return true;
}

export function wireSelectionEvents(callbacks) {
  const host = $("slideHost");
  const hoverBox = $("selHoverBox");
  const wrap = $("stageCanvasWrap");

  host?.addEventListener("mousemove", (e) => {
    const target = e.target.closest('.ps-el[data-selectable="true"]');
    if (!target || !hoverBox) {
      if (hoverBox) hoverBox.style.display = "none";
      return;
    }
    if (state.selectedElement && target.dataset.primId === state.selectedElement.primId) {
      hoverBox.style.display = "none";
      return;
    }
    const box = readLogicalBox(target);
    hoverBox.style.left = `${box.left}px`;
    hoverBox.style.top = `${box.top}px`;
    hoverBox.style.width = `${box.width}px`;
    hoverBox.style.height = `${box.height}px`;
    hoverBox.style.display = "block";
  });

  host?.addEventListener("mouseleave", () => {
    if (hoverBox) hoverBox.style.display = "none";
  });

  host?.addEventListener("click", (e) => {
    const target = e.target.closest('.ps-el[data-selectable="true"]');
    e.stopPropagation();
    if (target) {
      selectElementNode(target, callbacks);
    } else {
      clearSelection(callbacks);
    }
  });

  wrap?.addEventListener("click", (e) => {
    if (e.target === wrap) {
      clearSelection(callbacks);
    }
  });
}
