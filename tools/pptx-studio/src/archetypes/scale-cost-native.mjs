/**
 * Native PowerPoint Resource Scale, Detection & Cost Governance Renderer (`archetype: "scale-cost-native"`).
 * Renders 3 stage cards with official Azure icons, detection/security KPI bands, progression connectors,
 * a native editable stacked USD cost bar chart, and cost-control governance pills — zero monolithic SVG.
 */
import { SLIDE_WIDTH_IN } from "../xml-utils.mjs";
import { makeIconPrimitive } from "../assets/icon-registry.mjs";
import { buildTitleRuns, makeCustomPill } from "./editorial-helpers.mjs";

const TIGHT_PAD = { l: 0.02, t: 0.01, r: 0.02, b: 0.01 };

function renderStageCard(stage, stageIdx, x, y, w, h, prims) {
  const softFill = stage.softFill ?? "F0F9FF";
  const softBorder = stage.softBorder ?? "BAE6FD";
  const costFill = stage.costFill ?? "EFF6FF";
  const costBorder = stage.costBorder ?? "93C5FD";
  const costText = stage.costText ?? "0369A1";
  const badgeText = stage.badge ?? String(stageIdx + 1).padStart(2, "0");

  // Card outer frame (neutral border, zero colored left/top rail)
  prims.push({
    kind: "shape",
    name: `Stage Card ${stage.title}`,
    geom: "roundRect",
    cornerRadius: 8000,
    x,
    y,
    w,
    h,
    fill: "FFFFFF",
    border: { hex: stage.featured ? "7DD3FC" : "CBD5E1", widthPt: stage.featured ? 1.1 : 0.85 },
    shadow: { hex: "0F172A", alpha: stage.featured ? 0.07 : 0.04, blurPt: 12, distPt: 3, angleDeg: 90 },
  });

  // Consistent rounded number pill (01 / 02 / 03) + stage title
  prims.push(
    makeCustomPill({
      name: `Stage Badge ${badgeText}`,
      x: Number((x + 0.13).toFixed(3)),
      y: Number((y + 0.12).toFixed(3)),
      w: 0.40,
      h: 0.25,
      text: badgeText,
      fill: softFill,
      border: { hex: softBorder, widthPt: 0.75 },
      textColor: costText,
      sizePt: 8.6,
      letterSpacingPt: 0.2,
      paddingIn: { l: 0.02, t: 0.01, r: 0.02, b: 0.01 },
    }),
  );
  prims.push({
    kind: "text",
    name: `Stage Title ${stage.title}`,
    x: Number((x + 0.59).toFixed(3)),
    y: Number((y + 0.11).toFixed(3)),
    w: Number((w - 0.71).toFixed(3)),
    h: 0.27,
    text: stage.title,
    fontRole: "display",
    sizePt: 10.6,
    bold: true,
    color: "0F172A",
    align: "left",
    valign: "middle",
    paddingIn: TIGHT_PAD,
  });

  // Scope pill
  prims.push({
    kind: "shape",
    name: `Stage Scope ${stage.title}`,
    geom: "roundRect",
    cornerRadius: 5500,
    x: Number((x + 0.13).toFixed(3)),
    y: Number((y + 0.43).toFixed(3)),
    w: Number((w - 0.26).toFixed(3)),
    h: 0.24,
    fill: softFill,
    border: { hex: softBorder, widthPt: 0.75 },
    text: {
      text: stage.scope,
      fontRole: "body",
      sizePt: 8.3,
      bold: true,
      color: costText,
      align: "center",
      valign: "middle",
      paddingIn: TIGHT_PAD,
    },
  });

  // Monthly USD cost band
  prims.push({
    kind: "shape",
    name: `Stage Cost Box ${stage.title}`,
    geom: "roundRect",
    cornerRadius: 5200,
    x: Number((x + 0.13).toFixed(3)),
    y: Number((y + 0.73).toFixed(3)),
    w: Number((w - 0.26).toFixed(3)),
    h: 0.53,
    fill: costFill,
    border: { hex: costBorder, widthPt: 0.9 },
    text: {
      paragraphs: [
        {
          align: "center",
          lineHeight: 1.05,
          spaceAfterPt: 1.5,
          runs: [{ text: stage.monthlyUsd, sizePt: 11.4, bold: true, color: costText }],
        },
        {
          align: "center",
          lineHeight: 1.05,
          runs: [{ text: stage.costBreakdown, sizePt: 7.2, bold: false, color: "475569" }],
        },
      ],
      fontRole: "display",
      valign: "middle",
      paddingIn: TIGHT_PAD,
    },
  });

  // 3 Azure spec rows with official icons
  let rowY = y + 1.34;
  for (const spec of stage.specs ?? []) {
    if (spec.icon) {
      const iconPrim = makeIconPrimitive({
        name: `Spec Icon ${stage.title} ${spec.title}`,
        iconRef: spec.icon,
        x: Number((x + 0.13).toFixed(3)),
        y: Number((rowY + 0.05).toFixed(3)),
        w: 0.24,
        h: 0.24,
        alt: spec.title,
      });
      if (iconPrim) prims.push(iconPrim);
    }
    prims.push({
      kind: "text",
      name: `Spec Text ${stage.title} ${spec.title}`,
      x: Number((x + 0.42).toFixed(3)),
      y: Number(rowY.toFixed(3)),
      w: Number((w - 0.53).toFixed(3)),
      h: 0.36,
      paragraphs: [
        {
          align: "left",
          lineHeight: 1.06,
          spaceAfterPt: 0.8,
          runs: [{ text: spec.title, sizePt: 8.2, bold: true, color: "0F172A" }],
        },
        {
          align: "left",
          lineHeight: 1.06,
          runs: [{ text: spec.detail, sizePt: 7.1, bold: false, color: "64748B" }],
        },
      ],
      fontRole: "body",
      valign: "middle",
      paddingIn: TIGHT_PAD,
    });
    rowY += 0.44;
  }

  // Divider line
  prims.push({
    kind: "connector",
    name: `Stage Divider ${stage.title}`,
    points: [[Number((x + 0.13).toFixed(3)), Number((y + 2.72).toFixed(3))], [Number((x + w - 0.13).toFixed(3)), Number((y + 2.72).toFixed(3))]],
    color: "E2E8F0",
    widthPt: 0.75,
    headEnd: "none",
    tailEnd: "none",
  });

  // Real-time change detection block
  if (stage.detection) {
    prims.push({
      kind: "shape",
      name: `Detection Box ${stage.title}`,
      geom: "roundRect",
      cornerRadius: 4800,
      x: Number((x + 0.13).toFixed(3)),
      y: Number((y + 2.83).toFixed(3)),
      w: Number((w - 0.26).toFixed(3)),
      h: 1.08,
      fill: "F8FAFC",
      border: { hex: "E2E8F0", widthPt: 0.75 },
      text: {
        paragraphs: [
          {
            align: "left",
            lineHeight: 1.06,
            spaceAfterPt: 2.2,
            runs: [{ text: stage.detection.label ?? "실시간 변경 감지", sizePt: 7.8, bold: true, color: "0369A1" }],
          },
          {
            align: "left",
            lineHeight: 1.08,
            spaceAfterPt: 2.0,
            runs: [{ text: stage.detection.headline, sizePt: 8.4, bold: true, color: "0F172A" }],
          },
          {
            align: "left",
            lineHeight: 1.12,
            runs: [{ text: stage.detection.detail, sizePt: 7.2, bold: false, color: "475569" }],
          },
        ],
        fontRole: "body",
        valign: "middle",
        paddingIn: { l: 0.09, t: 0.03, r: 0.07, b: 0.03 },
      },
    });
  }

  // Security detection coverage block
  if (stage.security) {
    prims.push({
      kind: "shape",
      name: `Security Box ${stage.title}`,
      geom: "roundRect",
      cornerRadius: 4800,
      x: Number((x + 0.13).toFixed(3)),
      y: Number((y + 4.01).toFixed(3)),
      w: Number((w - 0.26).toFixed(3)),
      h: 1.08,
      fill: "F8FAFC",
      border: { hex: "E2E8F0", widthPt: 0.75 },
      text: {
        paragraphs: [
          {
            align: "left",
            lineHeight: 1.06,
            spaceAfterPt: 2.2,
            runs: [{ text: stage.security.label ?? "보안 탐지 수준", sizePt: 7.8, bold: true, color: "047857" }],
          },
          {
            align: "left",
            lineHeight: 1.08,
            spaceAfterPt: 2.0,
            runs: [{ text: stage.security.headline, sizePt: 8.4, bold: true, color: "0F172A" }],
          },
          {
            align: "left",
            lineHeight: 1.12,
            runs: [{ text: stage.security.detail, sizePt: 7.2, bold: false, color: "475569" }],
          },
        ],
        fontRole: "body",
        valign: "middle",
        paddingIn: { l: 0.09, t: 0.03, r: 0.07, b: 0.03 },
      },
    });
  }
}

function renderCostChartCard(chart, x, y, w, h, prims) {
  prims.push({
    kind: "shape",
    name: "Cost Chart Card",
    geom: "roundRect",
    cornerRadius: 4800,
    x,
    y,
    w,
    h,
    fill: "FFFFFF",
    border: { hex: "CBD5E1", widthPt: 0.9 },
  });

  prims.push({
    kind: "text",
    name: "Cost Chart Title",
    x: x + 0.16,
    y: y + 0.10,
    w: 2.35,
    h: 0.24,
    text: chart.title ?? "월 예상 비용 분해 (USD)",
    fontRole: "display",
    sizePt: 10.2,
    bold: true,
    color: "0F172A",
    align: "left",
    valign: "middle",
    paddingIn: TIGHT_PAD,
  });
  prims.push({
    kind: "text",
    name: "Cost Chart Basis",
    x: x + w - 1.55,
    y: y + 0.10,
    w: 1.40,
    h: 0.24,
    text: chart.basis ?? "Korea Central PAYG",
    fontRole: "body",
    sizePt: 7.6,
    color: "64748B",
    align: "right",
    valign: "middle",
    paddingIn: TIGHT_PAD,
  });

  // Compact 2x2 legend
  const series = chart.series ?? [
    { key: "compute", label: "컴퓨트 (ACA / AKS)", color: "0284C7" },
    { key: "db", label: "PostgreSQL DB", color: "0EA5E9" },
    { key: "network", label: "이벤트 · 로그 · 사설망", color: "10B981" },
    { key: "ai", label: "AI 분석 (예산 상한)", color: "F59E0B" },
  ];
  series.forEach((s, i) => {
    const col = i % 2;
    const row = Math.floor(i / 2);
    const lx = x + 0.16 + col * 1.92;
    const ly = y + 0.39 + row * 0.20;
    prims.push({
      kind: "shape",
      name: `Chart Legend Swatch ${s.key}`,
      geom: "roundRect",
      cornerRadius: 12000,
      x: lx,
      y: ly + 0.04,
      w: 0.11,
      h: 0.11,
      fill: s.color,
      border: "none",
    });
    prims.push({
      kind: "text",
      name: `Chart Legend Label ${s.key}`,
      x: lx + 0.15,
      y: ly,
      w: 1.72,
      h: 0.19,
      text: s.label,
      fontRole: "body",
      sizePt: 7.5,
      color: "475569",
      align: "left",
      valign: "middle",
      paddingIn: TIGHT_PAD,
    });
  });

  // Plot area
  const plotX = x + 0.54;
  const plotW = w - 0.72;
  const plotTop = y + 0.92;
  const plotBottom = y + h - 0.62;
  const plotH = plotBottom - plotTop;
  const maxVal = chart.maxUsd ?? 4500;

  for (const tick of [0, 1500, 3000, 4500]) {
    const ty = plotBottom - (tick / maxVal) * plotH;
    prims.push({
      kind: "connector",
      name: `Chart Grid ${tick}`,
      points: [[plotX, ty], [plotX + plotW, ty]],
      color: tick === 0 ? "94A3B8" : "E2E8F0",
      widthPt: tick === 0 ? 0.9 : 0.6,
      dash: tick === 0 ? "solid" : "sysDash",
      headEnd: "none",
      tailEnd: "none",
    });
    prims.push({
      kind: "text",
      name: `Chart Y Tick ${tick}`,
      x: x + 0.08,
      y: ty - 0.10,
      w: 0.42,
      h: 0.20,
      text: tick === 0 ? "$0" : `$${(tick / 1000).toFixed(1)}k`,
      fontRole: "body",
      sizePt: 7.3,
      color: "64748B",
      align: "right",
      valign: "middle",
      paddingIn: TIGHT_PAD,
    });
  }

  const bars = chart.bars ?? [];
  const slotW = plotW / Math.max(1, bars.length);
  const barW = Math.min(0.68, slotW * 0.52);

  bars.forEach((bar, i) => {
    const bx = plotX + i * slotW + (slotW - barW) / 2;
    let curY = plotBottom;
    for (const s of series) {
      const val = Number(bar.values?.[s.key] ?? 0);
      if (val <= 0) continue;
      const segH = Math.max(0.03, (val / maxVal) * plotH);
      curY -= segH;
      prims.push({
        kind: "shape",
        name: `Cost Bar ${bar.label} ${s.key}`,
        geom: "rect",
        x: bx,
        y: curY,
        w: barW,
        h: segH,
        fill: s.color,
        border: { hex: "FFFFFF", widthPt: 0.4 },
      });
    }

    // Value label above bar
    prims.push({
      kind: "text",
      name: `Cost Bar Value ${bar.label}`,
      x: plotX + i * slotW,
      y: Math.max(plotTop - 0.18, curY - 0.22),
      w: slotW,
      h: 0.20,
      text: bar.totalLabel,
      fontRole: "display",
      sizePt: 8.1,
      bold: true,
      color: "0F172A",
      align: "center",
      valign: "bottom",
      paddingIn: TIGHT_PAD,
    });

    // X-axis category label
    prims.push({
      kind: "text",
      name: `Cost Bar Axis ${bar.label}`,
      x: plotX + i * slotW,
      y: plotBottom + 0.05,
      w: slotW,
      h: 0.34,
      paragraphs: [
        { align: "center", lineHeight: 1.05, runs: [{ text: bar.label, sizePt: 8.0, bold: true, color: "0F172A" }] },
        { align: "center", lineHeight: 1.05, runs: [{ text: bar.sublabel ?? "", sizePt: 7.1, color: "64748B" }] },
      ],
      fontRole: "body",
      valign: "top",
      paddingIn: TIGHT_PAD,
    });
  });

  // Budget cap annotation footer inside chart card
  if (chart.capNote) {
    prims.push({
      kind: "text",
      name: "Cost Cap Note",
      x: x + 0.14,
      y: y + h - 0.24,
      w: w - 0.28,
      h: 0.20,
      text: chart.capNote,
      fontRole: "body",
      sizePt: 7.1,
      bold: true,
      color: "B45309",
      align: "center",
      valign: "middle",
      paddingIn: TIGHT_PAD,
    });
  }
}

function renderGovernanceCard(gov, x, y, w, h, prims) {
  prims.push({
    kind: "shape",
    name: "Cost Governance Card",
    geom: "roundRect",
    cornerRadius: 4800,
    x,
    y,
    w,
    h,
    fill: "F8FAFC",
    border: { hex: "CBD5E1", widthPt: 0.9 },
  });

  prims.push({
    kind: "text",
    name: "Cost Governance Headline",
    x: x + 0.16,
    y: y + 0.10,
    w: w - 0.32,
    h: 0.24,
    text: gov.title ?? "실시간 1차 압축 · 저비용 로그 계층화 (~74% 절감)",
    fontRole: "display",
    sizePt: 9.4,
    bold: true,
    color: "0369A1",
    align: "left",
    valign: "middle",
    paddingIn: TIGHT_PAD,
  });

  if (gov.body) {
    prims.push({
      kind: "text",
      name: "Cost Governance Body",
      x: x + 0.16,
      y: y + 0.35,
      w: w - 0.32,
      h: 0.44,
      text: gov.body,
      fontRole: "body",
      sizePt: 7.5,
      color: "475569",
      align: "left",
      valign: "top",
      lineHeight: 1.18,
      paddingIn: TIGHT_PAD,
    });
  }

  // 2x2 governance lever tiles
  const levers = (gov.levers ?? []).slice(0, 4);
  const gapX = 0.10;
  const gapY = 0.08;
  const tileW = (w - 0.30 - gapX) / 2;
  const tileH = 0.51;
  const startY = y + 0.80;

  levers.forEach((lv, i) => {
    const col = i % 2;
    const row = Math.floor(i / 2);
    const tx = x + 0.15 + col * (tileW + gapX);
    const ty = startY + row * (tileH + gapY);
    prims.push({
      kind: "shape",
      name: `Governance Lever ${lv.title}`,
      geom: "roundRect",
      cornerRadius: 4200,
      x: tx,
      y: ty,
      w: tileW,
      h: tileH,
      fill: "FFFFFF",
      border: { hex: "CBD5E1", widthPt: 0.8 },
      text: {
        paragraphs: [
          { align: "left", lineHeight: 1.06, spaceAfterPt: 1.5, runs: [{ text: lv.title, sizePt: 8.2, bold: true, color: "0F172A" }] },
          { align: "left", lineHeight: 1.06, runs: [{ text: lv.detail, sizePt: 7.1, color: "64748B" }] },
        ],
        fontRole: "body",
        valign: "middle",
        paddingIn: { l: 0.08, t: 0.02, r: 0.06, b: 0.02 },
      },
    });
  });
}

export function renderScaleCostNative(slide, idx, total, theme, { makeFooter } = {}) {
  const marginX = 0.72;
  const usableW = Number((SLIDE_WIDTH_IN - marginX * 2).toFixed(3));
  const prims = [
    // Subtle luminous sky glow matching Slides 3, 10 & 12
    {
      kind: "shape",
      name: "Scale Cost Glow",
      geom: "ellipse",
      x: 6.9,
      y: 0.0,
      w: 6.2,
      h: 5.0,
      fill: {
        type: "radial",
        stops: [
          { pos: 0, hex: "38BDF8", alpha: 0.10 },
          { pos: 60, hex: "0EA5E9", alpha: 0.035 },
          { pos: 100, hex: "F8FAFC", alpha: 0.0 },
        ],
      },
      border: "none",
    },
  ];

  if (slide.eyebrow) {
    prims.push(
      makeCustomPill({
        name: "Scale Cost Eyebrow",
        x: marginX,
        y: 0.38,
        w: slide.eyebrowW ?? 2.65,
        h: 0.32,
        text: slide.eyebrow,
        fill: { hex: "E0F2FE", alpha: 0.92 },
        border: { hex: "7DD3FC", alpha: 0.85, widthPt: 0.8 },
        textColor: "0369A1",
        sizePt: 9.5,
      }),
    );
  }

  prims.push({
    kind: "text",
    name: "Scale Cost Headline",
    x: marginX,
    y: 0.78,
    w: usableW,
    h: 0.56,
    runs: buildTitleRuns(slide.title, {
      sizePt: 25.5,
      bold: true,
      fontRole: "display",
      color: "0F172A",
      accentColor: "0284C7",
    }),
    align: "left",
    valign: "middle",
    lineHeight: 1.15,
    animate: { preset: "fade-glide", delayMs: 80, durMs: 460 },
  });

  // Left: 3 Stage Cards with progression connectors (aligned to marginX=0.72)
  const stages = (slide.stages ?? []).slice(0, 3);
  const stageY = 1.44;
  const stageH = 5.22;
  const stageGap = 0.14;
  const stageStartX = marginX;
  const stageW = 2.42;

  stages.forEach((stage, i) => {
    const sx = Number((stageStartX + i * (stageW + stageGap)).toFixed(3));
    renderStageCard(stage, i, sx, stageY, stageW, stageH, prims);
    if (i < stages.length - 1) {
      prims.push({
        kind: "connector",
        name: `Stage Progression ${i + 1}`,
        points: [
          [Number((sx + stageW + 0.02).toFixed(3)), Number((stageY + 0.99).toFixed(3))],
          [Number((sx + stageW + stageGap - 0.02).toFixed(3)), Number((stageY + 0.99).toFixed(3))],
        ],
        color: "64748B",
        widthPt: 1.2,
        headEnd: "none",
        tailEnd: "triangle",
        arrowSize: "sm",
      });
    }
  });

  // Right: Stacked Cost Breakdown Chart + Governance Levers (bottom flush at stageY + stageH)
  const rightX = Number((stageStartX + 3 * stageW + 2 * stageGap + 0.18).toFixed(3));
  const rightW = Number((SLIDE_WIDTH_IN - marginX - rightX).toFixed(3));
  const chartH = 3.10;
  const govGap = 0.12;
  const govH = Number((stageH - chartH - govGap).toFixed(3));
  renderCostChartCard(slide.costChart ?? {}, rightX, stageY, rightW, chartH, prims);
  renderGovernanceCard(slide.costGovernance ?? {}, rightX, Number((stageY + chartH + govGap).toFixed(3)), rightW, govH, prims);

  // Subtle methodology footnote directly beneath the cards, clear of unified makeFooter
  if (slide.sourceNote) {
    prims.push({
      kind: "text",
      name: "Scale Cost Source Note",
      x: marginX,
      y: 6.73,
      w: usableW,
      h: 0.22,
      text: slide.sourceNote,
      fontRole: "body",
      sizePt: 7.4,
      color: "64748B",
      align: "left",
      valign: "middle",
      paddingIn: TIGHT_PAD,
    });
  }

  if (typeof makeFooter === "function") {
    prims.push(...makeFooter(idx + 1, total, slide.footer, false, theme));
  }

  return {
    id: slide.id,
    archetype: slide.archetype,
    dark: false,
    preserveOwnSurface: true,
    background: {
      type: "linear",
      angle: 135,
      stops: [
        { pos: 0, hex: "F8FAFC" },
        { pos: 55, hex: "F1F5F9" },
        { pos: 100, hex: "EFF6FF" },
      ],
    },
    transition: slide.transition ?? "fade",
    speakerNotes: slide.speakerNotes ?? "",
    primitives: prims,
  };
}
