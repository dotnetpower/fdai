/** Direct canvas manipulation geometry, smart guides, alignment, grouping, layers, clipboard, format painter, anchor connectors, rulers & 50-step history (Items 36-52). */

export const SAFE_MARGIN_IN = 0.72;
export const SLIDE_W_IN = 13.333333;
export const SLIDE_H_IN = 7.5;

const round3 = (n) => Math.round(Number(n) * 1000) / 1000;

/** Item 37 & 49: Drag delta & micro-nudge (1px / Shift 10px at 96dpi). */
export function applyDragDelta(el, dxIn, dyIn) {
  if (!el || el.locked) return el;
  return { ...el, x: round3(Number(el.x ?? 0) + Number(dxIn ?? 0)), y: round3(Number(el.y ?? 0) + Number(dyIn ?? 0)) };
}

export function nudgeElement(el, direction, shift = false) {
  if (!el || el.locked) return el;
  const stepIn = (shift ? 10 : 1) / 96;
  const map = { left: [-stepIn, 0], right: [stepIn, 0], up: [0, -stepIn], down: [0, stepIn] };
  const [dx, dy] = map[direction] ?? [0, 0];
  return applyDragDelta(el, dx, dy);
}

/** Item 37: 8-handle resize with optional Shift aspect-ratio lock. */
export function applyResizeHandle(el, handle, dxIn, dyIn, keepAspect = false) {
  if (!el || el.locked) return el;
  let x = Number(el.x ?? 0);
  let y = Number(el.y ?? 0);
  let w = Math.max(0.15, Number(el.w ?? 1));
  let h = Math.max(0.15, Number(el.h ?? 1));
  const ratio = w / h;
  const dx = Number(dxIn ?? 0);
  const dy = Number(dyIn ?? 0);

  if (handle.includes("e")) w = Math.max(0.15, w + dx);
  if (handle.includes("s")) h = Math.max(0.15, h + dy);
  if (handle.includes("w")) {
    const nw = Math.max(0.15, w - dx);
    x += w - nw;
    w = nw;
  }
  if (handle.includes("n")) {
    const nh = Math.max(0.15, h - dy);
    y += h - nh;
    h = nh;
  }
  if (keepAspect && handle.length === 2) {
    h = Math.max(0.15, w / ratio);
  }
  return { ...el, x: round3(x), y: round3(y), w: round3(w), h: round3(h) };
}

/** Item 38: Element rotation with 15-degree snap. */
export function snapRotation(deg, snap = true) {
  const norm = ((Number(deg ?? 0) % 360) + 360) % 360;
  return snap ? (Math.round(norm / 15) * 15) % 360 : round3(norm);
}

/** Item 39: Smart guides, magnetic snap (center/edge/safe-margin) & equal-spacing distance badges. */
export function computeSmartGuides(moving, peers = [], canvasW = SLIDE_W_IN, canvasH = SLIDE_H_IN, threshold = 0.08) {
  const mx = Number(moving.x ?? 0);
  const my = Number(moving.y ?? 0);
  const mw = Number(moving.w ?? 1);
  const mh = Number(moving.h ?? 1);
  const mcx = mx + mw / 2;
  const mcy = my + mh / 2;
  const guides = [];
  let snappedX = mx;
  let snappedY = my;

  const vTargets = [
    { val: SAFE_MARGIN_IN, kind: "margin" },
    { val: canvasW / 2, kind: "center" },
    { val: canvasW - SAFE_MARGIN_IN, kind: "margin" },
    ...peers.flatMap((p) => [
      { val: Number(p.x ?? 0), kind: "edge" },
      { val: Number(p.x ?? 0) + Number(p.w ?? 0) / 2, kind: "center" },
      { val: Number(p.x ?? 0) + Number(p.w ?? 0), kind: "edge" },
    ]),
  ];
  const hTargets = [
    { val: SAFE_MARGIN_IN, kind: "margin" },
    { val: canvasH / 2, kind: "center" },
    { val: canvasH - SAFE_MARGIN_IN, kind: "margin" },
    ...peers.flatMap((p) => [
      { val: Number(p.y ?? 0), kind: "edge" },
      { val: Number(p.y ?? 0) + Number(p.h ?? 0) / 2, kind: "center" },
      { val: Number(p.y ?? 0) + Number(p.h ?? 0), kind: "edge" },
    ]),
  ];

  for (const t of vTargets) {
    if (Math.abs(mx - t.val) <= threshold) { snappedX = t.val; guides.push({ axis: "x", pos: round3(t.val), kind: t.kind }); break; }
    if (Math.abs(mcx - t.val) <= threshold) { snappedX = t.val - mw / 2; guides.push({ axis: "x", pos: round3(t.val), kind: t.kind }); break; }
    if (Math.abs(mx + mw - t.val) <= threshold) { snappedX = t.val - mw; guides.push({ axis: "x", pos: round3(t.val), kind: t.kind }); break; }
  }
  for (const t of hTargets) {
    if (Math.abs(my - t.val) <= threshold) { snappedY = t.val; guides.push({ axis: "y", pos: round3(t.val), kind: t.kind }); break; }
    if (Math.abs(mcy - t.val) <= threshold) { snappedY = t.val - mh / 2; guides.push({ axis: "y", pos: round3(t.val), kind: t.kind }); break; }
    if (Math.abs(my + mh - t.val) <= threshold) { snappedY = t.val - mh; guides.push({ axis: "y", pos: round3(t.val), kind: t.kind }); break; }
  }

  const distances = peers
    .filter((p) => Math.abs((Number(p.y ?? 0) + Number(p.h ?? 0) / 2) - mcy) < 0.8)
    .map((p) => {
      const px = Number(p.x ?? 0);
      const pw = Number(p.w ?? 0);
      const gap = px >= snappedX + mw ? px - (snappedX + mw) : (snappedX >= px + pw ? snappedX - (px + pw) : 0);
      return gap > 0.01 ? { peerId: p.id ?? p.name, axis: "x", gapIn: round3(gap) } : null;
    })
    .filter(Boolean);

  return { x: round3(snappedX), y: round3(snappedY), guides, distances };
}

/** Item 40: Marquee rectangle multi-selection. */
export function selectByMarquee(elements = [], marquee) {
  const rx1 = Math.min(marquee.x, marquee.x + marquee.w);
  const rx2 = Math.max(marquee.x, marquee.x + marquee.w);
  const ry1 = Math.min(marquee.y, marquee.y + marquee.h);
  const ry2 = Math.max(marquee.y, marquee.y + marquee.h);
  return elements.filter((el) => {
    if (el.hidden || el.locked) return false;
    const ex1 = Number(el.x ?? 0);
    const ex2 = ex1 + Number(el.w ?? 0);
    const ey1 = Number(el.y ?? 0);
    const ey2 = ey1 + Number(el.h ?? 0);
    return ex1 <= rx2 && ex2 >= rx1 && ey1 <= ry2 && ey2 >= ry1;
  });
}

/** Item 41: Align (left/center/right/top/middle/bottom) & Distribute (horizontal/vertical). */
export function alignElements(elements = [], mode = "left") {
  if (elements.length < 2) return elements;
  const xs = elements.map((e) => Number(e.x ?? 0));
  const rights = elements.map((e) => Number(e.x ?? 0) + Number(e.w ?? 0));
  const ys = elements.map((e) => Number(e.y ?? 0));
  const bottoms = elements.map((e) => Number(e.y ?? 0) + Number(e.h ?? 0));
  const minX = Math.min(...xs), maxR = Math.max(...rights), midX = (minX + maxR) / 2;
  const minY = Math.min(...ys), maxB = Math.max(...bottoms), midY = (minY + maxB) / 2;

  return elements.map((el) => {
    if (el.locked) return el;
    const w = Number(el.w ?? 0), h = Number(el.h ?? 0);
    if (mode === "left") return { ...el, x: round3(minX) };
    if (mode === "center") return { ...el, x: round3(midX - w / 2) };
    if (mode === "right") return { ...el, x: round3(maxR - w) };
    if (mode === "top") return { ...el, y: round3(minY) };
    if (mode === "middle") return { ...el, y: round3(midY - h / 2) };
    if (mode === "bottom") return { ...el, y: round3(maxB - h) };
    return el;
  });
}

export function distributeElements(elements = [], axis = "horizontal") {
  if (elements.length < 3) return elements;
  const isH = axis === "horizontal";
  const sorted = [...elements].sort((a, b) => Number(isH ? a.x : a.y) - Number(isH ? b.x : b.y));
  const first = sorted[0];
  const last = sorted[sorted.length - 1];
  const span = (Number(isH ? last.x : last.y) + Number(isH ? last.w : last.h)) - Number(isH ? first.x : first.y);
  const sumSizes = sorted.reduce((acc, el) => acc + Number(isH ? el.w : el.h), 0);
  const gap = (span - sumSizes) / (sorted.length - 1);

  let cursor = Number(isH ? first.x : first.y);
  const updated = new Map();
  for (const el of sorted) {
    updated.set(el, isH ? { ...el, x: round3(cursor) } : { ...el, y: round3(cursor) });
    cursor += Number(isH ? el.w : el.h) + gap;
  }
  return elements.map((el) => updated.get(el) ?? el);
}

/** Item 42: Group & Ungroup (Ctrl+G / Ctrl+Shift+G). */
export function groupElements(elements = [], targetIds = [], groupId = `grp-${Date.now()}`) {
  const idSet = new Set(targetIds);
  const members = elements.filter((e) => idSet.has(e.id));
  if (members.length < 2) return elements;
  const minX = Math.min(...members.map((e) => Number(e.x ?? 0)));
  const minY = Math.min(...members.map((e) => Number(e.y ?? 0)));
  const maxX = Math.max(...members.map((e) => Number(e.x ?? 0) + Number(e.w ?? 0)));
  const maxY = Math.max(...members.map((e) => Number(e.y ?? 0) + Number(e.h ?? 0)));
  const group = {
    id: groupId,
    kind: "group",
    name: `Group (${members.length})`,
    x: round3(minX), y: round3(minY), w: round3(maxX - minX), h: round3(maxY - minY),
    children: members,
  };
  return [...elements.filter((e) => !idSet.has(e.id)), group];
}

export function ungroupElement(elements = [], groupId) {
  const out = [];
  for (const el of elements) {
    if (el.id === groupId && el.kind === "group" && Array.isArray(el.children)) {
      out.push(...el.children);
    } else {
      out.push(el);
    }
  }
  return out;
}

/** Item 43: Layer Z-order, visibility, lock, rename. */
export function reorderLayer(elements = [], id, action = "forward") {
  const idx = elements.findIndex((e) => e.id === id);
  if (idx < 0) return elements;
  const list = [...elements];
  const [item] = list.splice(idx, 1);
  if (action === "front") list.push(item);
  else if (action === "back") list.unshift(item);
  else if (action === "forward") list.splice(Math.min(list.length, idx + 1), 0, item);
  else if (action === "backward") list.splice(Math.max(0, idx - 1), 0, item);
  return list;
}

export function updateLayerMeta(elements = [], id, patch = {}) {
  return elements.map((e) => (e.id === id ? { ...e, ...patch } : e));
}

/** Item 44 & 45: Clipboard clone & Format Painter. */
export function cloneElementsForPaste(elements = [], offsetIn = 0.2) {
  return elements.map((el, i) => ({
    ...JSON.parse(JSON.stringify(el)),
    id: `${el.id ?? "el"}-copy-${Date.now()}-${i}`,
    x: round3(Number(el.x ?? 0) + offsetIn),
    y: round3(Number(el.y ?? 0) + offsetIn),
  }));
}

export function extractFormatStyle(el) {
  return {
    fill: el?.fill ?? null,
    border: el?.border ?? null,
    shadow: el?.shadow ?? null,
    cornerRadius: el?.cornerRadius ?? null,
    color: el?.color ?? el?.runs?.[0]?.color ?? null,
    sizePt: el?.sizePt ?? el?.runs?.[0]?.sizePt ?? null,
    bold: el?.bold ?? el?.runs?.[0]?.bold ?? null,
    fontRole: el?.fontRole ?? null,
  };
}

export function applyFormatStyle(targetEl, style) {
  if (!targetEl || !style) return targetEl;
  const out = { ...targetEl };
  for (const k of ["fill", "border", "shadow", "cornerRadius", "color", "sizePt", "bold", "fontRole"]) {
    if (style[k] !== null && style[k] !== undefined) out[k] = style[k];
  }
  return out;
}

/** Item 46: Anchor point connectors that dynamically follow moved shapes. */
export function getAnchorPoint(el, anchor = "right") {
  const x = Number(el.x ?? 0), y = Number(el.y ?? 0), w = Number(el.w ?? 1), h = Number(el.h ?? 1);
  if (anchor === "top") return [round3(x + w / 2), round3(y)];
  if (anchor === "bottom") return [round3(x + w / 2), round3(y + h)];
  if (anchor === "left") return [round3(x), round3(y + h / 2)];
  return [round3(x + w), round3(y + h / 2)];
}

export function computeDynamicConnectorPoints(fromEl, fromAnchor, toEl, toAnchor) {
  return [getAnchorPoint(fromEl, fromAnchor), getAnchorPoint(toEl, toAnchor)];
}

/** Item 51: Reset element layout override back to archetype default. */
export function resetElementLayoutOverride(slide, elId) {
  if (!slide || !slide.layoutOverrides) return slide;
  const next = { ...slide.layoutOverrides };
  delete next[elId];
  return { ...slide, layoutOverrides: next };
}

/** Item 52: 50-step Undo/Redo history timeline. */
export class HistoryTimeline {
  constructor(maxSteps = 50) {
    this.maxSteps = Math.max(1, maxSteps);
    this.entries = [];
    this.cursor = -1;
  }

  push(snapshot, label = "Edit") {
    if (this.cursor < this.entries.length - 1) {
      this.entries = this.entries.slice(0, this.cursor + 1);
    }
    this.entries.push({ label, timestamp: Date.now(), snapshot: JSON.parse(JSON.stringify(snapshot)) });
    if (this.entries.length > this.maxSteps) {
      this.entries.shift();
    }
    this.cursor = this.entries.length - 1;
    return this.cursor;
  }

  undo() {
    if (this.cursor <= 0) return null;
    this.cursor -= 1;
    return JSON.parse(JSON.stringify(this.entries[this.cursor].snapshot));
  }

  redo() {
    if (this.cursor >= this.entries.length - 1) return null;
    this.cursor += 1;
    return JSON.parse(JSON.stringify(this.entries[this.cursor].snapshot));
  }

  jumpTo(index) {
    if (index < 0 || index >= this.entries.length) return null;
    this.cursor = index;
    return JSON.parse(JSON.stringify(this.entries[index].snapshot));
  }

  list() {
    return this.entries.map((e, i) => ({ index: i, label: e.label, timestamp: e.timestamp, active: i === this.cursor }));
  }
}
