/**
 * Executive Abstract Architecture Renderer (`archetype: "architecture-overview-native"`).
 * Renders a calm, high-clarity 3-tier abstract architecture flow for the main keynote deck
 * (Access & Control -> Customer-Owned FDAI Core -> Managed Azure Subscriptions + 3 Pillars),
 * intentionally distinct from the high-density engineering Appendix diagrams.
 * Emits 100% native editable OOXML shapes (<p:sp>), straight connectors (<p:cxnSp>),
 * and individual official Azure SVG icons (<p:pic>).
 */
import { SLIDE_WIDTH_IN } from "../xml-utils.mjs";
import { makeIconPrimitive } from "../assets/icon-registry.mjs";
import { buildTitleRuns, makeCustomPill } from "./editorial-helpers.mjs";

const TIGHT_PAD = { l: 0.02, t: 0.01, r: 0.02, b: 0.01 };

function renderSideColumn(col, x, y, w, h, prims) {
  const badgeFill = col.badgeFill ?? "E0F2FE";
  const badgeBorder = col.badgeBorder ?? "7DD3FC";
  const badgeText = col.badgeText ?? "0369A1";

  // Neutral outer card frame (zero colored left/top rail)
  prims.push({
    kind: "shape",
    name: `Overview Tier ${col.number ?? ""} ${col.title ?? ""}`.trim(),
    geom: "roundRect",
    cornerRadius: 8500,
    x,
    y,
    w,
    h,
    fill: "FFFFFF",
    border: { hex: "CBD5E1", alpha: 0.9, widthPt: 0.9 },
    shadow: { hex: "0F172A", alpha: 0.05, blurPt: 14, distPt: 4, angleDeg: 90 },
  });

  // Number badge + Title
  prims.push(
    makeCustomPill({
      name: `Overview Tier Badge ${col.number ?? ""}`,
      x: Number((x + 0.16).toFixed(3)),
      y: Number((y + 0.15).toFixed(3)),
      w: 0.42,
      h: 0.28,
      text: col.number ?? "01",
      fill: badgeFill,
      border: { hex: badgeBorder, widthPt: 0.75 },
      textColor: badgeText,
      sizePt: 9.0,
      letterSpacingPt: 0.2,
      paddingIn: { l: 0.02, t: 0.01, r: 0.02, b: 0.01 },
    }),
  );

  prims.push({
    kind: "text",
    name: `Overview Tier Title ${col.title ?? ""}`,
    x: Number((x + 0.65).toFixed(3)),
    y: Number((y + 0.11).toFixed(3)),
    w: Number((w - 0.79).toFixed(3)),
    h: 0.34,
    paragraphs: [
      {
        align: "left",
        lineHeight: 1.05,
        spaceAfterPt: 1,
        runs: [{ text: col.title ?? "", sizePt: 12.2, bold: true, color: "0F172A" }],
      },
      ...(col.subtitle
        ? [
            {
              align: "left",
              lineHeight: 1.05,
              runs: [{ text: col.subtitle, sizePt: 7.8, bold: false, color: "64748B" }],
            },
          ]
        : []),
    ],
    fontRole: "display",
    valign: "middle",
    paddingIn: TIGHT_PAD,
  });

  // Subtle horizontal divider under column header
  prims.push({
    kind: "connector",
    name: `Overview Tier Divider ${col.number ?? ""}`,
    points: [
      [Number((x + 0.16).toFixed(3)), Number((y + 0.56).toFixed(3))],
      [Number((x + w - 0.16).toFixed(3)), Number((y + 0.56).toFixed(3))],
    ],
    color: "E2E8F0",
    widthPt: 0.75,
    headEnd: "none",
    tailEnd: "none",
  });

  // Spacious icon item tiles inside column
  const items = (col.items ?? []).slice(0, 3);
  const itemStartY = y + 0.68;
  const itemGap = 0.12;
  const availH = h - 0.84;
  const itemH = Number(((availH - itemGap * (items.length - 1)) / Math.max(1, items.length)).toFixed(3));

  items.forEach((item, idx) => {
    const iy = Number((itemStartY + idx * (itemH + itemGap)).toFixed(3));
    const ix = Number((x + 0.16).toFixed(3));
    const iw = Number((w - 0.32).toFixed(3));

    prims.push({
      kind: "shape",
      name: `Overview Item ${col.number ?? ""}-${idx + 1} ${item.title ?? ""}`,
      geom: "roundRect",
      cornerRadius: 6500,
      x: ix,
      y: iy,
      w: iw,
      h: itemH,
      fill: "F8FAFC",
      border: { hex: "E2E8F0", widthPt: 0.8 },
    });

    if (item.icon) {
      const iconSize = 0.36;
      const iconPrim = makeIconPrimitive({
        name: `Overview Icon ${item.title ?? idx}`,
        iconRef: item.icon,
        x: Number((ix + 0.13).toFixed(3)),
        y: Number((iy + (itemH - iconSize) / 2).toFixed(3)),
        w: iconSize,
        h: iconSize,
        alt: item.title ?? "",
      });
      if (iconPrim) prims.push(iconPrim);
    }

    const textX = item.icon ? ix + 0.58 : ix + 0.14;
    const textW = item.icon ? iw - 0.68 : iw - 0.28;
    prims.push({
      kind: "text",
      name: `Overview Item Text ${item.title ?? idx}`,
      x: Number(textX.toFixed(3)),
      y: Number((iy + 0.06).toFixed(3)),
      w: Number(textW.toFixed(3)),
      h: Number((itemH - 0.12).toFixed(3)),
      paragraphs: [
        {
          align: "left",
          lineHeight: 1.12,
          spaceAfterPt: 2.5,
          runs: [{ text: item.title ?? "", sizePt: 10.2, bold: true, color: "0F172A" }],
        },
        ...(item.detail
          ? [
              {
                align: "left",
                lineHeight: 1.18,
                runs: [{ text: item.detail, sizePt: 8.3, bold: false, color: "475569" }],
              },
            ]
          : []),
      ],
      fontRole: "body",
      valign: "middle",
      paddingIn: TIGHT_PAD,
    });
  });
}

function renderCenterCore(core, x, y, w, h, prims) {
  // Luminous sky-tinted customer subscription boundary container (no colored top/left rail)
  prims.push({
    kind: "shape",
    name: `Overview Core Frame ${core.title ?? ""}`,
    geom: "roundRect",
    cornerRadius: 10000,
    x,
    y,
    w,
    h,
    fill: "F0F9FF",
    border: { hex: "7DD3FC", widthPt: 1.15 },
    shadow: { hex: "0284C7", alpha: 0.08, blurPt: 16, distPt: 4, angleDeg: 90 },
  });

  // Core badge + Title + Right Sovereignty Pill
  prims.push(
    makeCustomPill({
      name: "Overview Core Badge",
      x: Number((x + 0.18).toFixed(3)),
      y: Number((y + 0.15).toFixed(3)),
      w: 0.42,
      h: 0.28,
      text: core.number ?? "02",
      fill: "0284C7",
      border: "none",
      textColor: "FFFFFF",
      sizePt: 9.0,
      letterSpacingPt: 0.2,
      paddingIn: { l: 0.02, t: 0.01, r: 0.02, b: 0.01 },
    }),
  );

  prims.push({
    kind: "text",
    name: "Overview Core Title",
    x: Number((x + 0.68).toFixed(3)),
    y: Number((y + 0.12).toFixed(3)),
    w: 1.84,
    h: 0.34,
    text: core.title ?? "FDAI 운영 코어",
    fontRole: "display",
    sizePt: 13.0,
    bold: true,
    color: "0F172A",
    align: "left",
    valign: "middle",
    paddingIn: TIGHT_PAD,
  });

  if (core.boundaryBadge) {
    const bw = core.boundaryBadgeW ?? 2.48;
    prims.push(
      makeCustomPill({
        name: "Overview Sovereignty Badge",
        x: Number((x + w - bw - 0.18).toFixed(3)),
        y: Number((y + 0.15).toFixed(3)),
        w: bw,
        h: 0.28,
        text: core.boundaryBadge,
        fill: "ECFDF5",
        border: { hex: "6EE7B7", widthPt: 0.8 },
        textColor: "047857",
        sizePt: 8.1,
      }),
    );
  }

  // 2x2 Abstract Capability Cards inside Customer Subscription Core
  const blocks = (core.blocks ?? []).slice(0, 4);
  const padX = 0.20;
  const gapX = 0.26;
  const gapY = 0.24;
  const cardW = Number(((w - padX * 2 - gapX) / 2).toFixed(3));
  const cardH = 1.16;
  const gridStartY = Number((y + 0.60).toFixed(3));

  const cardRects = [];
  blocks.forEach((blk, idx) => {
    const col = idx % 2;
    const row = Math.floor(idx / 2);
    const cx = Number((x + padX + col * (cardW + gapX)).toFixed(3));
    const cy = Number((gridStartY + row * (cardH + gapY)).toFixed(3));
    cardRects.push({ x: cx, y: cy, w: cardW, h: cardH });

    prims.push({
      kind: "shape",
      name: `Core Block ${idx + 1} ${blk.title ?? ""}`,
      geom: "roundRect",
      cornerRadius: 7500,
      x: cx,
      y: cy,
      w: cardW,
      h: cardH,
      fill: "FFFFFF",
      border: { hex: "CBD5E1", widthPt: 0.85 },
      shadow: { hex: "0F172A", alpha: 0.04, blurPt: 10, distPt: 2, angleDeg: 90 },
    });

    if (blk.icon) {
      const iconSize = 0.40;
      const iconPrim = makeIconPrimitive({
        name: `Core Block Icon ${blk.title ?? idx}`,
        iconRef: blk.icon,
        x: Number((cx + 0.14).toFixed(3)),
        y: Number((cy + 0.16).toFixed(3)),
        w: iconSize,
        h: iconSize,
        alt: blk.title ?? "",
      });
      if (iconPrim) prims.push(iconPrim);
    }

    prims.push({
      kind: "text",
      name: `Core Block Title ${blk.title ?? idx}`,
      x: Number((cx + 0.62).toFixed(3)),
      y: Number((cy + 0.12).toFixed(3)),
      w: Number((cardW - 0.72).toFixed(3)),
      h: 0.46,
      paragraphs: [
        {
          align: "left",
          lineHeight: 1.08,
          spaceAfterPt: 1.5,
          runs: [{ text: blk.title ?? "", sizePt: 10.6, bold: true, color: "0F172A" }],
        },
        ...(blk.tech
          ? [
              {
                align: "left",
                lineHeight: 1.08,
                runs: [{ text: blk.tech, sizePt: 8.1, bold: true, color: "0369A1" }],
              },
            ]
          : []),
      ],
      fontRole: "display",
      valign: "middle",
      paddingIn: TIGHT_PAD,
    });

    if (blk.detail) {
      prims.push({
        kind: "text",
        name: `Core Block Detail ${blk.title ?? idx}`,
        x: Number((cx + 0.15).toFixed(3)),
        y: Number((cy + 0.66).toFixed(3)),
        w: Number((cardW - 0.30).toFixed(3)),
        h: 0.40,
        text: blk.detail,
        fontRole: "body",
        sizePt: 8.3,
        color: "475569",
        align: "left",
        valign: "middle",
        lineHeight: 1.18,
        paddingIn: TIGHT_PAD,
      });
    }
  });

  // Clean internal flow arrows linking the 2x2 Core Blocks
  if (cardRects.length === 4) {
    const [tl, tr, bl, br] = cardRects;
    const midTopY = Number((tl.y + tl.h / 2).toFixed(3));
    const midBotY = Number((bl.y + bl.h / 2).toFixed(3));
    const midLeftX = Number((tl.x + tl.w / 2).toFixed(3));
    const midRightX = Number((tr.x + tr.w / 2).toFixed(3));

    const internalLinks = [
      // Runtime <-> AI Analysis
      { name: "Core Link Runtime-AI", pts: [[tl.x + tl.w + 0.02, midTopY], [tr.x - 0.02, midTopY]], headEnd: "triangle", tailEnd: "triangle" },
      // Events -> Ontology DB
      { name: "Core Link Event-DB", pts: [[bl.x + bl.w + 0.02, midBotY], [br.x - 0.02, midBotY]], headEnd: "none", tailEnd: "triangle" },
      // Events -> Runtime
      { name: "Core Link Event-Runtime", pts: [[midLeftX, bl.y - 0.02], [midLeftX, tl.y + tl.h + 0.02]], headEnd: "none", tailEnd: "triangle" },
      // AI <-> Ontology DB
      { name: "Core Link AI-DB", pts: [[midRightX, tr.y + tr.h + 0.02], [midRightX, br.y - 0.02]], headEnd: "triangle", tailEnd: "triangle" },
    ];
    for (const ln of internalLinks) {
      prims.push({
        kind: "connector",
        name: ln.name,
        points: ln.pts,
        color: "38BDF8",
        widthPt: 1.15,
        headEnd: ln.headEnd,
        tailEnd: ln.tailEnd,
        arrowSize: "sm",
      });
    }
  }

  // Bottom Shared Security & Observability Foundation Strip inside Core
  const foundation = (core.foundation ?? []).slice(0, 2);
  if (foundation.length > 0) {
    const fy = Number((y + h - 0.62).toFixed(3));
    const fw = Number((w - padX * 2).toFixed(3));
    const fh = 0.46;
    prims.push({
      kind: "shape",
      name: "Core Shared Foundation Strip",
      geom: "roundRect",
      cornerRadius: 6500,
      x: Number((x + padX).toFixed(3)),
      y: fy,
      w: fw,
      h: fh,
      fill: "FFFFFF",
      border: { hex: "BAE6FD", widthPt: 0.85 },
    });

    const halfW = Number((fw / foundation.length).toFixed(3));
    foundation.forEach((fItem, fi) => {
      const fx = Number((x + padX + fi * halfW).toFixed(3));
      if (fi > 0) {
        prims.push({
          kind: "connector",
          name: `Foundation Divider ${fi}`,
          points: [[fx, fy + 0.10], [fx, fy + fh - 0.10]],
          color: "E2E8F0",
          widthPt: 0.75,
          headEnd: "none",
          tailEnd: "none",
        });
      }
      if (fItem.icon) {
        const iconPrim = makeIconPrimitive({
          name: `Foundation Icon ${fItem.title ?? fi}`,
          iconRef: fItem.icon,
          x: Number((fx + 0.14).toFixed(3)),
          y: Number((fy + 0.10).toFixed(3)),
          w: 0.26,
          h: 0.26,
          alt: fItem.title ?? "",
        });
        if (iconPrim) prims.push(iconPrim);
      }
      prims.push({
        kind: "text",
        name: `Foundation Text ${fItem.title ?? fi}`,
        x: Number((fx + 0.46).toFixed(3)),
        y: Number((fy + 0.05).toFixed(3)),
        w: Number((halfW - 0.56).toFixed(3)),
        h: Number((fh - 0.10).toFixed(3)),
        runs: [
          { text: `${fItem.title ?? ""}  `, sizePt: 8.8, bold: true, color: "0F172A" },
          { text: fItem.detail ?? "", sizePt: 8.0, bold: false, color: "475569" },
        ],
        fontRole: "body",
        align: "left",
        valign: "middle",
        paddingIn: TIGHT_PAD,
      });
    });
  }
}

function renderFlowConnector(flow, x1, x2, y, prims) {
  const isReverse = flow.direction === "left";
  const color = flow.color ?? "0284C7";
  const dash = flow.dash ?? "solid";
  const pts = isReverse ? [[x2 - 0.04, y], [x1 + 0.04, y]] : [[x1 + 0.04, y], [x2 - 0.04, y]];

  prims.push({
    kind: "connector",
    name: `Overview Flow ${flow.label ?? ""}`,
    points: pts,
    color,
    widthPt: 1.45,
    dash,
    headEnd: "none",
    tailEnd: "triangle",
    arrowSize: "sm",
  });

  if (flow.label) {
    const midX = (x1 + x2) / 2;
    const lw = Number(Math.max(0.66, x2 - x1 - 0.06).toFixed(3));
    prims.push({
      kind: "shape",
      name: `Overview Flow Label ${flow.label}`,
      geom: "roundRect",
      cornerRadius: 50000,
      x: Number((midX - lw / 2).toFixed(3)),
      y: Number((y - 0.34).toFixed(3)),
      w: lw,
      h: 0.25,
      fill: "FFFFFF",
      border: { hex: "CBD5E1", widthPt: 0.7 },
      text: {
        text: flow.label,
        fontRole: "body",
        sizePt: 7.4,
        bold: true,
        color,
        align: "center",
        valign: "middle",
        paddingIn: TIGHT_PAD,
      },
    });
  }
}

function renderBottomPillars(pillars, marginX, usableW, y, h, prims) {
  const list = (pillars ?? []).slice(0, 3);
  if (list.length === 0) return;
  const gap = 0.20;
  const cardW = Number(((usableW - gap * (list.length - 1)) / list.length).toFixed(3));

  list.forEach((p, idx) => {
    const cx = Number((marginX + idx * (cardW + gap)).toFixed(3));
    prims.push({
      kind: "shape",
      name: `Overview Pillar Card ${idx + 1}`,
      geom: "roundRect",
      cornerRadius: 8500,
      x: cx,
      y,
      w: cardW,
      h,
      fill: "FFFFFF",
      border: { hex: "CBD5E1", alpha: 0.85, widthPt: 0.85 },
      shadow: { hex: "0F172A", alpha: 0.04, blurPt: 12, distPt: 3, angleDeg: 90 },
    });

    prims.push(
      makeCustomPill({
        name: `Overview Pillar Badge ${idx + 1}`,
        x: Number((cx + 0.16).toFixed(3)),
        y: Number((y + 0.14).toFixed(3)),
        w: 0.40,
        h: 0.26,
        text: p.badge ?? String(idx + 1).padStart(2, "0"),
        fill: p.badgeFill ?? "E0F2FE",
        border: { hex: p.badgeBorder ?? "7DD3FC", widthPt: 0.7 },
        textColor: p.badgeText ?? "0369A1",
        sizePt: 8.6,
        letterSpacingPt: 0.2,
        paddingIn: { l: 0.02, t: 0.01, r: 0.02, b: 0.01 },
      }),
    );

    prims.push({
      kind: "text",
      name: `Overview Pillar Title ${idx + 1}`,
      x: Number((cx + 0.64).toFixed(3)),
      y: Number((y + 0.11).toFixed(3)),
      w: Number((cardW - 0.78).toFixed(3)),
      h: 0.32,
      text: p.title ?? "",
      fontRole: "display",
      sizePt: 11.4,
      bold: true,
      color: "0F172A",
      align: "left",
      valign: "middle",
      paddingIn: TIGHT_PAD,
    });

    prims.push({
      kind: "text",
      name: `Overview Pillar Detail ${idx + 1}`,
      x: Number((cx + 0.16).toFixed(3)),
      y: Number((y + 0.48).toFixed(3)),
      w: Number((cardW - 0.32).toFixed(3)),
      h: Number((h - 0.56).toFixed(3)),
      text: p.detail ?? "",
      fontRole: "body",
      sizePt: 8.8,
      color: "475569",
      align: "left",
      valign: "top",
      lineHeight: 1.28,
      paddingIn: TIGHT_PAD,
    });
  });
}

export function renderArchitectureOverviewNative(slide, idx, total, theme, { makeFooter } = {}) {
  const marginX = 0.72;
  const usableW = Number((SLIDE_WIDTH_IN - marginX * 2).toFixed(3));
  const prims = [
    // Subtle luminous sky glow matching Slides 3 & 12
    {
      kind: "shape",
      name: "Overview Glow",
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
        name: "Overview Eyebrow",
        x: marginX,
        y: 0.38,
        w: slide.eyebrowW ?? 3.15,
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
    name: "Overview Headline",
    x: marginX,
    y: 0.78,
    w: usableW,
    h: 0.56,
    runs: buildTitleRuns(slide.title, {
      sizePt: 25.5,
      bold: true,
      fontRole: "display",
      color: "0F172A",
      accentColor: slide.accentColor ?? "0284C7",
    }),
    align: "left",
    valign: "middle",
    lineHeight: 1.15,
    animate: { preset: "fade-glide", delayMs: 80, durMs: 460 },
  });

  const ov = slide.overview ?? {};
  const tierY = 1.48;
  const tierH = 4.06;
  const sideW = 2.50;
  const gapW = 0.80;
  const centerW = Number((usableW - sideW * 2 - gapW * 2).toFixed(3));
  const leftX = marginX;
  const centerX = Number((leftX + sideW + gapW).toFixed(3));
  const rightX = Number((centerX + centerW + gapW).toFixed(3));

  renderSideColumn(ov.left ?? {}, leftX, tierY, sideW, tierH, prims);
  renderCenterCore(ov.core ?? {}, centerX, tierY, centerW, tierH, prims);
  renderSideColumn(ov.right ?? {}, rightX, tierY, sideW, tierH, prims);

  // Inter-tier labeled flow connectors
  const leftFlows = (ov.leftFlows ?? []).slice(0, 2);
  if (leftFlows[0]) renderFlowConnector(leftFlows[0], leftX + sideW, centerX, tierY + 1.56, prims);
  if (leftFlows[1]) renderFlowConnector(leftFlows[1], leftX + sideW, centerX, tierY + 2.92, prims);

  const rightFlows = (ov.rightFlows ?? []).slice(0, 2);
  if (rightFlows[0]) renderFlowConnector(rightFlows[0], centerX + centerW, rightX, tierY + 1.56, prims);
  if (rightFlows[1]) renderFlowConnector(rightFlows[1], centerX + centerW, rightX, tierY + 2.92, prims);

  // Bottom 3 executive takeaway pillars
  renderBottomPillars(ov.pillars ?? [], marginX, usableW, 5.72, 1.14, prims);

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
