/** Mermaid / D2 / PlantUML -> Native OOXML Shape + Connector automatic layout converter (Item 68). */

function parseNodeToken(token) {
  const s = String(token ?? "").trim();
  const bOpen = s.indexOf("[");
  const bClose = s.lastIndexOf("]");
  if (bOpen > 0 && bClose > bOpen) {
    return { id: s.slice(0, bOpen).trim(), label: s.slice(bOpen + 1, bClose).trim() };
  }
  if (bOpen === 0 && bClose > 0) {
    const inner = s.slice(1, bClose).trim();
    return { id: inner, label: inner };
  }
  const pOpen = s.indexOf("(");
  const pClose = s.lastIndexOf(")");
  if (pOpen > 0 && pClose > pOpen) {
    return { id: s.slice(0, pOpen).trim(), label: s.slice(pOpen + 1, pClose).trim() };
  }
  return { id: s, label: s };
}

export function parseDiagramDsl(source, format = "auto") {
  const text = String(source ?? "").trim();
  const detected = format !== "auto"
    ? format
    : (/^\s*(?:flowchart|graph)\s+/i.test(text)
      ? "mermaid"
      : (text.includes("@startuml") || (text.includes("[") && text.includes("-->")) ? "plantuml" : "d2"));

  const nodes = new Map();
  const edges = [];
  const ensureNode = (n) => {
    if (!n.id) return;
    if (!nodes.has(n.id)) {
      nodes.set(n.id, { id: n.id, label: n.label || n.id });
    } else if (n.label && n.label !== n.id && nodes.get(n.id).label === n.id) {
      nodes.get(n.id).label = n.label;
    }
  };

  for (const rawLine of text.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith("%%") || line.startsWith("#") || line.startsWith("//") || line.startsWith("@") || /^(?:flowchart|graph)\s+/i.test(line)) {
      continue;
    }
    const arrow = line.includes("-->") ? "-->" : (line.includes("==>") ? "==>" : (line.includes("->") ? "->" : null));
    if (!arrow) continue;
    const idx = line.indexOf(arrow);
    const leftRaw = line.slice(0, idx).trim();
    let rightRaw = line.slice(idx + arrow.length).trim();
    let edgeLabel = "";

    if (rightRaw.startsWith("|")) {
      const endPipe = rightRaw.indexOf("|", 1);
      if (endPipe > 1) {
        edgeLabel = rightRaw.slice(1, endPipe).trim();
        rightRaw = rightRaw.slice(endPipe + 1).trim();
      }
    } else if (rightRaw.includes(":")) {
      const colonIdx = rightRaw.indexOf(":");
      edgeLabel = rightRaw.slice(colonIdx + 1).trim();
      rightRaw = rightRaw.slice(0, colonIdx).trim();
    }

    const fromNode = parseNodeToken(leftRaw);
    const toNode = parseNodeToken(rightRaw);
    if (fromNode.id && toNode.id) {
      ensureNode(fromNode);
      ensureNode(toNode);
      edges.push({ from: fromNode.id, to: toNode.id, label: edgeLabel });
    }
  }

  return { format: detected, nodes: [...nodes.values()], edges };
}

export function convertDiagramDslToPrimitives(source, options = {}) {
  const parsed = parseDiagramDsl(source, options.format ?? "auto");
  const area = { x: options.x ?? 0.9, y: options.y ?? 2.0, w: options.w ?? 11.5, h: options.h ?? 4.5 };
  const palette = options.palette ?? ["2563EB", "0EA5E9", "10B981", "8B5CF6", "F59E0B"];
  const count = Math.max(1, parsed.nodes.length);
  const cols = Math.min(4, count);
  const rows = Math.ceil(count / cols);
  const cellW = area.w / cols;
  const cellH = area.h / rows;
  const nodeW = Math.min(2.35, cellW * 0.72);
  const nodeH = Math.min(0.95, cellH * 0.56);

  const posMap = new Map();
  const primitives = [];

  parsed.nodes.forEach((n, idx) => {
    const col = idx % cols;
    const row = Math.floor(idx / cols);
    const x = area.x + col * cellW + (cellW - nodeW) / 2;
    const y = area.y + row * cellH + (cellH - nodeH) / 2;
    posMap.set(n.id, { x, y, w: nodeW, h: nodeH });
    primitives.push({
      kind: "shape",
      name: `DSL Node ${n.label}`,
      geom: "roundRect",
      cornerRadius: 10000,
      x, y, w: nodeW, h: nodeH,
      fill: palette[idx % palette.length],
      border: "none",
      text: { runs: [{ text: n.label, bold: true, sizePt: 11.5, color: "FFFFFF" }], align: "center", valign: "middle" },
    });
  });

  parsed.edges.forEach((e, ei) => {
    const a = posMap.get(e.from);
    const b = posMap.get(e.to);
    if (!a || !b) return;
    primitives.push({
      kind: "connector",
      name: `DSL Edge ${ei + 1}`,
      points: [[a.x + a.w, a.y + a.h / 2], [b.x, b.y + b.h / 2]],
      color: "64748B",
      widthPt: 1.4,
      tailEnd: "triangle",
    });
  });

  return { ...parsed, primitives };
}
