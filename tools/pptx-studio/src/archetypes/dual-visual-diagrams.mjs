/**
 * Native PowerPoint visual diagrams for `dual-visual-showcase` cards (Slide 3).
 * Replaces monolithic embedded SVGs with 100% editable shapes, nodes, and <p:cxnSp> connectors.
 */

const TIGHT_PAD = { l: 0.02, t: 0.01, r: 0.02, b: 0.01 };

function buildSpecializedAiVisual({ x, y, w, h }, prims) {
  // Subtle light panel background
  prims.push({
    kind: "shape",
    name: "Specialized AI Canvas",
    geom: "roundRect",
    cornerRadius: 6500,
    x,
    y,
    w,
    h,
    fill: { type: "linear", angle: 135, stops: [{ pos: 0, hex: "F8FAFC" }, { pos: 100, hex: "ECFEFF" }] },
    border: { hex: "E2E8F0", widthPt: 0.8 },
  });

  // Left card: General LLM (broad scattered probabilistic signals)
  const leftX = x + 0.16;
  const leftY = y + 0.20;
  const leftW = 1.62;
  const leftH = h - 0.40;
  prims.push({
    kind: "shape",
    name: "General LLM Card",
    geom: "roundRect",
    cornerRadius: 6000,
    x: leftX,
    y: leftY,
    w: leftW,
    h: leftH,
    fill: "FFFFFF",
    border: { hex: "CBD5E1", widthPt: 0.85 },
  });
  prims.push({
    kind: "text",
    name: "General LLM Title",
    x: leftX + 0.06,
    y: leftY + 0.08,
    w: leftW - 0.12,
    h: 0.24,
    text: "GENERAL LLM",
    fontRole: "display",
    sizePt: 8.6,
    bold: true,
    color: "64748B",
    align: "center",
    valign: "middle",
    paddingIn: TIGHT_PAD,
  });

  const scatterPts = [
    [leftX + 0.30, leftY + 0.56],
    [leftX + 0.78, leftY + 0.46],
    [leftX + 1.24, leftY + 0.60],
    [leftX + 0.42, leftY + 0.96],
    [leftX + 0.92, leftY + 0.88],
    [leftX + 1.32, leftY + 1.02],
  ];
  const scatterEdges = [[0, 1], [1, 2], [3, 4], [4, 5]];
  for (const [a, b] of scatterEdges) {
    prims.push({
      kind: "connector",
      name: `General LLM Edge ${a}-${b}`,
      points: [scatterPts[a], scatterPts[b]],
      color: "CBD5E1",
      widthPt: 0.75,
      dash: "sysDash",
      headEnd: "none",
      tailEnd: "none",
    });
  }
  scatterPts.forEach(([px, py], i) => {
    prims.push({
      kind: "shape",
      name: `General LLM Node ${i + 1}`,
      geom: "ellipse",
      x: px - 0.055,
      y: py - 0.055,
      w: 0.11,
      h: 0.11,
      fill: i % 2 === 0 ? "CBD5E1" : "94A3B8",
      border: "none",
    });
  });

  prims.push({
    kind: "text",
    name: "General LLM Caption",
    x: leftX + 0.06,
    y: leftY + leftH - 0.30,
    w: leftW - 0.12,
    h: 0.22,
    text: "Broad · Probabilistic",
    fontRole: "body",
    sizePt: 7.4,
    color: "64748B",
    align: "center",
    valign: "middle",
    paddingIn: TIGHT_PAD,
  });

  // Center transition arrow
  const arrowY = y + h / 2;
  prims.push({
    kind: "connector",
    name: "Specialized AI Transition Arrow",
    points: [[leftX + leftW + 0.08, arrowY], [leftX + leftW + 0.56, arrowY]],
    color: "059669",
    widthPt: 1.6,
    headEnd: "none",
    tailEnd: "triangle",
    arrowSize: "med",
  });

  // Right card: Domain-Specialized Ops AI (precision grid + decisive move)
  const rightX = leftX + leftW + 0.64;
  const rightY = y + 0.16;
  const rightW = x + w - rightX - 0.16;
  const rightH = h - 0.32;
  prims.push({
    kind: "shape",
    name: "Specialized Ops AI Card",
    geom: "roundRect",
    cornerRadius: 6500,
    x: rightX,
    y: rightY,
    w: rightW,
    h: rightH,
    fill: "FFFFFF",
    border: { hex: "059669", widthPt: 1.15 },
  });
  prims.push({
    kind: "text",
    name: "Specialized Ops AI Title",
    x: rightX + 0.10,
    y: rightY + 0.08,
    w: rightW - 0.20,
    h: 0.24,
    text: "DOMAIN-SPECIALIZED OPS AI",
    fontRole: "display",
    sizePt: 8.8,
    bold: true,
    color: "047857",
    align: "center",
    valign: "middle",
    paddingIn: TIGHT_PAD,
  });

  // Precision Go-inspired 4x3 grid using native connectors
  const gridX = rightX + 0.36;
  const gridY = rightY + 0.42;
  const gridW = rightW - 0.72;
  const gridH = rightH - 0.86;
  for (let c = 0; c <= 3; c += 1) {
    const gx = gridX + (gridW * c) / 3;
    prims.push({
      kind: "connector",
      name: `Ops Grid V${c}`,
      points: [[gx, gridY], [gx, gridY + gridH]],
      color: "E2E8F0",
      widthPt: 0.7,
      headEnd: "none",
      tailEnd: "none",
    });
  }
  for (let r = 0; r <= 2; r += 1) {
    const gy = gridY + (gridH * r) / 2;
    prims.push({
      kind: "connector",
      name: `Ops Grid H${r}`,
      points: [[gridX, gy], [gridX + gridW, gy]],
      color: "E2E8F0",
      widthPt: 0.7,
      headEnd: "none",
      tailEnd: "none",
    });
  }

  // Strategic stones + precision decision target
  const stones = [
    { gx: 0, gy: 0, fill: "1E293B", border: "0F172A" },
    { gx: 1, gy: 0, fill: "FFFFFF", border: "94A3B8" },
    { gx: 1, gy: 1, fill: "1E293B", border: "0F172A" },
    { gx: 2, gy: 2, fill: "FFFFFF", border: "94A3B8" },
    { gx: 3, gy: 0, fill: "FFFFFF", border: "94A3B8" },
  ];
  stones.forEach((s, i) => {
    const sx = gridX + (gridW * s.gx) / 3;
    const sy = gridY + (gridH * s.gy) / 2;
    prims.push({
      kind: "shape",
      name: `Ops Stone ${i + 1}`,
      geom: "ellipse",
      x: sx - 0.085,
      y: sy - 0.085,
      w: 0.17,
      h: 0.17,
      fill: s.fill,
      border: { hex: s.border, widthPt: 0.9 },
    });
  });

  // Highlighted precision signal node at (2, 1)
  const targetX = gridX + (gridW * 2) / 3;
  const targetY = gridY + (gridH * 1) / 2;
  prims.push({
    kind: "shape",
    name: "Precision Signal Ring",
    geom: "ellipse",
    x: targetX - 0.17,
    y: targetY - 0.17,
    w: 0.34,
    h: 0.34,
    fill: { hex: "10B981", alpha: 0.16 },
    border: { hex: "059669", widthPt: 1.0, dash: "sysDash" },
  });
  prims.push({
    kind: "shape",
    name: "Precision Signal Core",
    geom: "ellipse",
    x: targetX - 0.095,
    y: targetY - 0.095,
    w: 0.19,
    h: 0.19,
    fill: "059669",
    border: { hex: "FFFFFF", widthPt: 1.1 },
  });

  // Bottom pill caption
  prims.push({
    kind: "shape",
    name: "Precision Signal Pill",
    geom: "roundRect",
    cornerRadius: 20000,
    x: rightX + rightW / 2 - 0.85,
    y: rightY + rightH - 0.34,
    w: 1.70,
    h: 0.24,
    fill: "ECFDF5",
    border: { hex: "6EE7B7", widthPt: 0.8 },
    text: {
      text: "Precision Signal · 지속 학습",
      fontRole: "body",
      sizePt: 7.4,
      bold: true,
      color: "047857",
      align: "center",
      valign: "middle",
      paddingIn: TIGHT_PAD,
    },
  });
}

function buildOntologyReasoningVisual({ x, y, w, h }, prims) {
  prims.push({
    kind: "shape",
    name: "Ontology Canvas",
    geom: "roundRect",
    cornerRadius: 6500,
    x,
    y,
    w,
    h,
    fill: { type: "linear", angle: 135, stops: [{ pos: 0, hex: "F8FAFC" }, { pos: 100, hex: "EFF6FF" }] },
    border: { hex: "E2E8F0", widthPt: 0.8 },
  });

  // Left card: Simple RAG (disconnected text chunks)
  const leftX = x + 0.16;
  const leftY = y + 0.20;
  const leftW = 1.62;
  const leftH = h - 0.40;
  prims.push({
    kind: "shape",
    name: "Simple RAG Card",
    geom: "roundRect",
    cornerRadius: 6000,
    x: leftX,
    y: leftY,
    w: leftW,
    h: leftH,
    fill: "FFFFFF",
    border: { hex: "CBD5E1", widthPt: 0.85 },
  });
  prims.push({
    kind: "text",
    name: "Simple RAG Title",
    x: leftX + 0.06,
    y: leftY + 0.08,
    w: leftW - 0.12,
    h: 0.24,
    text: "SIMPLE RAG",
    fontRole: "display",
    sizePt: 8.6,
    bold: true,
    color: "64748B",
    align: "center",
    valign: "middle",
    paddingIn: TIGHT_PAD,
  });

  const chunks = [
    { cx: leftX + 0.16, cy: leftY + 0.40, cw: 0.62, label: "Chunk A" },
    { cx: leftX + 0.86, cy: leftY + 0.48, cw: 0.60, label: "Chunk B" },
    { cx: leftX + 0.20, cy: leftY + 0.86, cw: 0.64, label: "Chunk C" },
    { cx: leftX + 0.90, cy: leftY + 0.94, cw: 0.56, label: "?" },
  ];
  chunks.forEach((ch, i) => {
    prims.push({
      kind: "shape",
      name: `RAG Chunk ${i + 1}`,
      geom: "roundRect",
      cornerRadius: 5000,
      x: ch.cx,
      y: ch.cy,
      w: ch.cw,
      h: 0.30,
      fill: i === 3 ? "FEF2F2" : "F8FAFC",
      border: { hex: i === 3 ? "FCA5A5" : "CBD5E1", widthPt: 0.8, dash: "sysDash" },
      text: {
        text: ch.label,
        fontRole: "body",
        sizePt: 7.4,
        bold: i === 3,
        color: i === 3 ? "DC2626" : "64748B",
        align: "center",
        valign: "middle",
        paddingIn: TIGHT_PAD,
      },
    });
  });

  prims.push({
    kind: "text",
    name: "Simple RAG Caption",
    x: leftX + 0.06,
    y: leftY + leftH - 0.30,
    w: leftW - 0.12,
    h: 0.22,
    text: "Isolated Text Chunks",
    fontRole: "body",
    sizePt: 7.4,
    color: "64748B",
    align: "center",
    valign: "middle",
    paddingIn: TIGHT_PAD,
  });

  // Center arrow
  const arrowY = y + h / 2;
  prims.push({
    kind: "connector",
    name: "Ontology Transition Arrow",
    points: [[leftX + leftW + 0.08, arrowY], [leftX + leftW + 0.56, arrowY]],
    color: "2563EB",
    widthPt: 1.6,
    headEnd: "none",
    tailEnd: "triangle",
    arrowSize: "med",
  });

  // Right card: Ontology-Grounded Reasoning graph
  const rightX = leftX + leftW + 0.64;
  const rightY = y + 0.16;
  const rightW = x + w - rightX - 0.16;
  const rightH = h - 0.32;
  prims.push({
    kind: "shape",
    name: "Ontology Graph Card",
    geom: "roundRect",
    cornerRadius: 6500,
    x: rightX,
    y: rightY,
    w: rightW,
    h: rightH,
    fill: "FFFFFF",
    border: { hex: "2563EB", widthPt: 1.15 },
  });
  prims.push({
    kind: "text",
    name: "Ontology Graph Title",
    x: rightX + 0.10,
    y: rightY + 0.08,
    w: rightW - 0.20,
    h: 0.24,
    text: "ONTOLOGY-GROUNDED REASONING",
    fontRole: "display",
    sizePt: 8.6,
    bold: true,
    color: "1D4ED8",
    align: "center",
    valign: "middle",
    paddingIn: TIGHT_PAD,
  });

  const cx = rightX + rightW / 2;
  const cy = rightY + rightH / 2 + 0.10;
  const satellites = [
    { id: "Asset", x: rightX + 0.22, y: rightY + 0.42, fill: "EFF6FF", border: "3B82F6", color: "1D4ED8", edgeLabel: "owns" },
    { id: "Event", x: rightX + rightW - 0.96, y: rightY + 0.42, fill: "FEF3C7", border: "D97706", color: "92400E", edgeLabel: "triggers" },
    { id: "Cause", x: rightX + 0.22, y: rightY + rightH - 0.56, fill: "FEE2E2", border: "EF4444", color: "991B1B", edgeLabel: "impacts" },
    { id: "Action", x: rightX + rightW - 0.96, y: rightY + rightH - 0.56, fill: "ECFDF5", border: "10B981", color: "065F46", edgeLabel: "verifies" },
  ];
  const nodeW = 0.74;
  const nodeH = 0.30;

  // Draw native connector edges from satellites to center ONTO CORE
  for (const sat of satellites) {
    const sx = sat.x + nodeW / 2;
    const sy = sat.y + nodeH / 2;
    prims.push({
      kind: "connector",
      name: `Ontology Edge ${sat.id}`,
      points: [[sx, sy], [cx, cy]],
      color: "93C5FD",
      widthPt: 1.0,
      headEnd: "none",
      tailEnd: "none",
    });
  }

  // Center ONTO CORE ellipse
  prims.push({
    kind: "shape",
    name: "Ontology Core Node",
    geom: "ellipse",
    x: cx - 0.36,
    y: cy - 0.30,
    w: 0.72,
    h: 0.60,
    fill: "1D4ED8",
    border: { hex: "BFDBFE", widthPt: 1.4 },
    text: {
      paragraphs: [
        { align: "center", lineHeight: 1.0, runs: [{ text: "ONTO", sizePt: 8.0, bold: true, color: "FFFFFF" }] },
        { align: "center", lineHeight: 1.0, runs: [{ text: "CORE", sizePt: 7.4, bold: true, color: "DBEAFE" }] },
      ],
      fontRole: "display",
      valign: "middle",
      paddingIn: TIGHT_PAD,
    },
  });

  // Satellite nodes
  for (const sat of satellites) {
    prims.push({
      kind: "shape",
      name: `Ontology Node ${sat.id}`,
      geom: "roundRect",
      cornerRadius: 8000,
      x: sat.x,
      y: sat.y,
      w: nodeW,
      h: nodeH,
      fill: sat.fill,
      border: { hex: sat.border, widthPt: 0.9 },
      text: {
        text: sat.id,
        fontRole: "display",
        sizePt: 8.0,
        bold: true,
        color: sat.color,
        align: "center",
        valign: "middle",
        paddingIn: TIGHT_PAD,
      },
    });
  }
}

export function renderDualNativeVisual(visualType, box, prims) {
  if (visualType === "specialized-ai") {
    buildSpecializedAiVisual(box, prims);
    return true;
  }
  if (visualType === "ontology-reasoning") {
    buildOntologyReasoningVisual(box, prims);
    return true;
  }
  return false;
}
