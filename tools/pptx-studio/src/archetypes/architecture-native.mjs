/**
 * Native PowerPoint Architecture Diagram Renderer (`archetype: "architecture-native"`).
 * Emits 100% editable OOXML shapes (<p:sp>), orthogonal/straight connectors (<p:cxnSp>/<a:custGeom>),
 * editable text boxes, and individual official Azure/Kubernetes SVG icons (<p:pic>).
 */
import { SLIDE_WIDTH_IN } from "../xml-utils.mjs";
import { makeIconPrimitive } from "../assets/icon-registry.mjs";
import { buildTitleRuns, makeCustomPill } from "./editorial-helpers.mjs";

const TIGHT_PAD = { l: 0.02, t: 0.01, r: 0.02, b: 0.01 };

function buildHeader(slide, prims) {
  const eyebrowColor = slide.eyebrowColor ?? "9A6B16";
  if (slide.eyebrow) {
    const isAppendix = /^APPENDIX\b/i.test(slide.eyebrow);
    const approxW = Math.min(5.6, Math.max(2.6, slide.eyebrow.length * 0.11 + 0.55));
    prims.push(
      makeCustomPill({
        name: "Arch Native Eyebrow",
        x: 0.36,
        y: 0.17,
        w: slide.eyebrowW ?? Number(approxW.toFixed(2)),
        h: 0.27,
        text: slide.eyebrow,
        fill: isAppendix ? { hex: "FEF3C7", alpha: 0.94 } : { hex: "E0F2FE", alpha: 0.92 },
        border: isAppendix
          ? { hex: "FCD34D", alpha: 0.9, widthPt: 0.75 }
          : { hex: "7DD3FC", alpha: 0.85, widthPt: 0.75 },
        textColor: isAppendix ? "92400E" : eyebrowColor,
        sizePt: 8.8,
      }),
    );
  }

  prims.push({
    kind: "text",
    name: "Arch Native Headline",
    x: 0.36,
    y: 0.47,
    w: SLIDE_WIDTH_IN - 0.72,
    h: 0.47,
    runs: buildTitleRuns(slide.title, {
      sizePt: 21.5,
      bold: true,
      fontRole: "display",
      color: "0F172A",
      accentColor: slide.accentColor ?? "0284C7",
    }),
    align: "left",
    valign: "middle",
    lineHeight: 1.08,
    paddingIn: TIGHT_PAD,
    animate: { preset: "fade-glide", delayMs: 80, durMs: 420 },
  });
}

function buildSectionHeadersAndLegend(diagram, prims) {
  for (const sh of diagram.sectionHeaders ?? []) {
    let textX = sh.x;
    if (sh.icon) {
      const iconPrim = makeIconPrimitive({
        name: `Section Icon ${sh.label}`,
        iconRef: sh.icon,
        x: sh.x,
        y: sh.y + 0.01,
        w: 0.22,
        h: 0.22,
        alt: sh.label,
      });
      if (iconPrim) {
        prims.push(iconPrim);
        textX = sh.x + 0.26;
      }
    }
    prims.push({
      kind: "text",
      name: `Section Header ${sh.label}`,
      x: textX,
      y: sh.y,
      w: sh.w ?? 3.6,
      h: 0.25,
      text: sh.label,
      fontRole: "display",
      sizePt: 10.2,
      bold: true,
      color: sh.color ?? "9A6B16",
      align: "left",
      valign: "middle",
      paddingIn: TIGHT_PAD,
    });
  }

  for (const item of diagram.legend ?? []) {
    const ly = item.y ?? 1.06;
    if (item.kind === "line") {
      prims.push({
        kind: "connector",
        name: `Legend Line ${item.label}`,
        points: [[item.x, ly + 0.12], [item.x + 0.34, ly + 0.12]],
        color: item.color ?? "475569",
        widthPt: 1.0,
        dash: item.dash ?? "solid",
        headEnd: "none",
        tailEnd: "triangle",
        arrowSize: "sm",
      });
      prims.push({
        kind: "text",
        name: `Legend Label ${item.label}`,
        x: item.x + 0.38,
        y: ly,
        w: item.w ?? 1.05,
        h: 0.24,
        text: item.label,
        fontRole: "body",
        sizePt: 8.2,
        color: "475569",
        align: "left",
        valign: "middle",
        paddingIn: TIGHT_PAD,
      });
    } else if (item.kind === "box") {
      prims.push({
        kind: "shape",
        name: `Legend Box ${item.label}`,
        geom: "rect",
        x: item.x,
        y: ly + 0.04,
        w: 0.20,
        h: 0.15,
        fill: item.fill ?? "FFFBEB",
        border: { hex: item.borderHex ?? "D97706", widthPt: 0.9, dash: item.dash },
      });
      prims.push({
        kind: "text",
        name: `Legend Label ${item.label}`,
        x: item.x + 0.25,
        y: ly,
        w: item.w ?? 1.45,
        h: 0.24,
        text: item.label,
        fontRole: "body",
        sizePt: 8.2,
        color: "475569",
        align: "left",
        valign: "middle",
        paddingIn: TIGHT_PAD,
      });
    }
  }
}

function buildZones(zones, prims) {
  for (const z of zones ?? []) {
    const borderHex = z.borderHex ?? "CBD5E1";
    const borderWidth = z.borderWidthPt ?? 0.95;
    prims.push({
      kind: "shape",
      name: `Zone ${z.title ?? z.id}`,
      geom: z.cornerRadius ? "roundRect" : "rect",
      cornerRadius: z.cornerRadius ?? 0,
      x: z.x,
      y: z.y,
      w: z.w,
      h: z.h,
      fill: z.fill ?? "FFFFFF",
      border: { hex: borderHex, widthPt: borderWidth, dash: z.borderDash },
    });

    const headerH = z.headerH ?? (z.headerFill ? 0.30 : 0.26);
    if (z.headerFill) {
      prims.push({
        kind: "shape",
        name: `Zone Header Band ${z.title ?? z.id}`,
        geom: "rect",
        x: z.x + 0.01,
        y: z.y + 0.01,
        w: z.w - 0.02,
        h: headerH,
        fill: z.headerFill,
        border: "none",
      });
    }

    let titleX = z.x + 0.10;
    if (z.icon) {
      const iconSz = z.iconSize ?? 0.20;
      const iconPrim = makeIconPrimitive({
        name: `Zone Icon ${z.title ?? z.id}`,
        iconRef: z.icon,
        x: z.x + 0.08,
        y: z.y + (headerH - iconSz) / 2 + 0.01,
        w: iconSz,
        h: iconSz,
        alt: z.title ?? z.id,
      });
      if (iconPrim) {
        prims.push(iconPrim);
        titleX = z.x + 0.08 + iconSz + 0.06;
      }
    }

    if (z.title) {
      const metaW = z.metaRight ? (z.metaW ?? 2.8) : 0;
      const titleW = Math.max(0.8, z.w - (titleX - z.x) - metaW - 0.12);
      const runs = [{ text: z.title, bold: true, color: z.titleColor ?? "0F172A", sizePt: z.titleSizePt ?? 9.2 }];
      if (z.subtitle) {
        runs.push({ text: `  ${z.subtitle}`, bold: false, color: z.subtitleColor ?? "64748B", sizePt: z.subtitleSizePt ?? 7.8 });
      }
      prims.push({
        kind: "text",
        name: `Zone Title ${z.title}`,
        x: titleX,
        y: z.y + 0.02,
        w: titleW,
        h: headerH,
        runs,
        fontRole: "display",
        align: "left",
        valign: "middle",
        paddingIn: TIGHT_PAD,
      });
    }

    if (z.metaRight) {
      const metaW = z.metaW ?? 2.8;
      prims.push({
        kind: "text",
        name: `Zone Meta ${z.title ?? z.id}`,
        x: z.x + z.w - metaW - 0.10,
        y: z.y + 0.02,
        w: metaW,
        h: headerH,
        text: z.metaRight,
        fontRole: "body",
        sizePt: 7.4,
        color: z.metaColor ?? "64748B",
        align: "right",
        valign: "middle",
        paddingIn: TIGHT_PAD,
      });
    }
  }
}

function buildNodes(nodes, prims) {
  for (const n of nodes ?? []) {
    const style = n.style ?? "card";

    if (style === "prohibition") {
      const cx = n.x + n.w / 2;
      const circleSz = n.circleSize ?? 0.34;
      prims.push({
        kind: "shape",
        name: `Prohibition Circle ${n.id}`,
        geom: "ellipse",
        x: cx - circleSz / 2,
        y: n.y,
        w: circleSz,
        h: circleSz,
        fill: "FFFFFF",
        border: { hex: n.borderHex ?? "DC2626", widthPt: 1.5 },
        text: {
          text: "×",
          sizePt: 14,
          bold: true,
          color: n.borderHex ?? "DC2626",
          align: "center",
          valign: "middle",
          paddingIn: { l: 0, t: 0, r: 0, b: 0 },
        },
      });
      if (n.title) {
        prims.push({
          kind: "text",
          name: `Prohibition Caption ${n.id}`,
          x: n.x,
          y: n.y + circleSz + 0.04,
          w: n.w,
          h: Math.max(0.45, n.h - circleSz - 0.04),
          text: n.title,
          fontRole: "body",
          sizePt: n.titleSizePt ?? 7.3,
          bold: true,
          color: n.titleColor ?? "B91C1C",
          align: "center",
          valign: "top",
          lineHeight: 1.15,
          paddingIn: TIGHT_PAD,
        });
      }
      continue;
    }

    if (style === "card") {
      const isHighlight = Boolean(n.highlight);
      prims.push({
        kind: "shape",
        name: `Node Card ${n.title ?? n.id}`,
        geom: "roundRect",
        cornerRadius: 4200,
        x: n.x,
        y: n.y,
        w: n.w,
        h: n.h,
        fill: n.fill ?? (isHighlight ? "FFFBEB" : "FFFFFF"),
        border: {
          hex: n.borderHex ?? (isHighlight ? "D97706" : "CBD5E1"),
          widthPt: n.borderWidthPt ?? (isHighlight ? 1.05 : 0.85),
          dash: n.borderDash,
        },
      });
    }

    const padX = style === "card" ? 0.08 : 0.04;
    const iconSz = n.iconSize ?? (style === "card" ? 0.27 : 0.26);
    let textX = n.x + padX;

    if (n.icon) {
      const iconY = n.y + (n.h - iconSz) / 2;
      const iconPrim = makeIconPrimitive({
        name: `Node Icon ${n.title ?? n.id}`,
        iconRef: n.icon,
        x: n.x + padX,
        y: iconY,
        w: iconSz,
        h: iconSz,
        alt: n.title ?? n.id,
      });
      if (iconPrim) {
        prims.push(iconPrim);
        textX = n.x + padX + iconSz + 0.07;
      }
    }

    const textW = Math.max(0.45, n.x + n.w - textX - 0.05);
    const paragraphs = [];
    if (n.title) {
      paragraphs.push({
        align: "left",
        lineHeight: 1.08,
        spaceAfterPt: n.detail ? 1.2 : 0,
        runs: [{
          text: n.title,
          sizePt: n.titleSizePt ?? (style === "card" ? 8.3 : 8.4),
          bold: true,
          color: n.titleColor ?? "0F172A",
        }],
      });
    }
    if (n.detail) {
      const lines = Array.isArray(n.detail) ? n.detail : String(n.detail).split("\n");
      for (const line of lines) {
        paragraphs.push({
          align: "left",
          lineHeight: 1.12,
          spaceAfterPt: 0.4,
          runs: [{
            text: line,
            sizePt: n.detailSizePt ?? 6.9,
            bold: false,
            color: n.detailColor ?? "475569",
          }],
        });
      }
    }

    prims.push({
      kind: "text",
      name: `Node Text ${n.title ?? n.id}`,
      x: textX,
      y: n.y + 0.02,
      w: textW,
      h: n.h - 0.04,
      paragraphs,
      fontRole: "body",
      valign: "middle",
      paddingIn: TIGHT_PAD,
    });
  }
}

function buildBridgeBars(bars, prims) {
  for (const bar of bars ?? []) {
    const runs = [];
    if (bar.boldPrefix) {
      runs.push({ text: bar.boldPrefix, bold: true, color: bar.prefixColor ?? "78350F", sizePt: bar.sizePt ?? 8.5 });
    }
    if (bar.text) {
      runs.push({ text: bar.text, bold: false, color: bar.textColor ?? "451A03", sizePt: bar.sizePt ?? 8.2 });
    }
    prims.push({
      kind: "shape",
      name: `Bridge Bar ${bar.id ?? bar.boldPrefix ?? ""}`,
      geom: "roundRect",
      cornerRadius: 3200,
      x: bar.x,
      y: bar.y,
      w: bar.w,
      h: bar.h,
      fill: bar.fill ?? "FFFBEB",
      border: { hex: bar.borderHex ?? "B45309", widthPt: bar.borderWidthPt ?? 1.1 },
      text: {
        runs,
        fontRole: "body",
        align: bar.align ?? "center",
        valign: "middle",
        paddingIn: { l: 0.08, t: 0.02, r: 0.08, b: 0.02 },
      },
    });
  }
}

function buildConnectors(connectors, prims) {
  for (const c of connectors ?? []) {
    prims.push({
      kind: "connector",
      name: c.name ?? `Edge ${c.id ?? ""}`,
      points: c.points,
      color: c.color ?? "475569",
      widthPt: c.widthPt ?? 0.95,
      dash: c.dash ?? "solid",
      headEnd: c.headEnd ?? "none",
      tailEnd: c.tailEnd ?? "triangle",
      arrowSize: c.arrowSize ?? "sm",
    });

    if (c.label) {
      const lx = c.labelX ?? 0;
      const ly = c.labelY ?? 0;
      const lw = c.labelW ?? 0.95;
      const lh = c.labelH ?? 0.22;
      if (c.labelBg) {
        prims.push({
          kind: "shape",
          name: `Edge Label Bg ${c.label}`,
          geom: "roundRect",
          cornerRadius: 3000,
          x: lx,
          y: ly,
          w: lw,
          h: lh,
          fill: c.labelBg,
          border: c.labelBorderHex ? { hex: c.labelBorderHex, widthPt: 0.6 } : "none",
        });
      }
      prims.push({
        kind: "text",
        name: `Edge Label ${c.label}`,
        x: lx,
        y: ly,
        w: lw,
        h: lh,
        text: c.label,
        fontRole: "body",
        sizePt: c.labelSizePt ?? 6.9,
        bold: Boolean(c.labelBold),
        color: c.labelColor ?? "334155",
        align: c.labelAlign ?? "center",
        valign: "middle",
        lineHeight: 1.08,
        paddingIn: { l: 0.01, t: 0.0, r: 0.01, b: 0.0 },
      });
    }
  }
}

export function renderArchitectureNative(slide, idx, total, theme) {
  const prims = [];
  const diagram = slide.diagram ?? {};

  buildHeader(slide, prims);
  buildSectionHeadersAndLegend(diagram, prims);
  buildZones(diagram.zones, prims);
  buildNodes(diagram.nodes, prims);
  buildBridgeBars(diagram.bridgeBars, prims);
  buildConnectors(diagram.connectors, prims);

  // Compact grounded source footnote + unified 2-digit slide counter
  const footText = slide.sourceNote ?? slide.footer ?? "";
  const captionPt = theme?.typography?.captionPt ?? 9.5;
  const mutedColor = theme?.text?.onLightMuted ?? "64748B";
  if (footText) {
    prims.push({
      kind: "text",
      name: `Footer Left S${idx + 1}`,
      x: 0.36,
      y: 7.06,
      w: 11.2,
      h: 0.28,
      text: footText,
      fontRole: "body",
      sizePt: 8.0,
      color: mutedColor,
      align: "left",
      valign: "middle",
      paddingIn: TIGHT_PAD,
    });
  }
  prims.push({
    kind: "text",
    name: `Slide Counter S${idx + 1}`,
    x: SLIDE_WIDTH_IN - 0.36 - 1.21,
    y: 7.06,
    w: 1.21,
    h: 0.28,
    runs: [{
      text: `${String(idx + 1).padStart(2, "0")} / ${String(total).padStart(2, "0")}`,
      sizePt: captionPt,
      bold: true,
      color: mutedColor,
    }],
    align: "right",
    valign: "middle",
    lineHeight: 1.0,
  });

  return {
    id: slide.id,
    archetype: slide.archetype,
    dark: false,
    preserveOwnSurface: true,
    background: "FFFFFF",
    transition: slide.transition ?? "fade",
    speakerNotes: slide.speakerNotes ?? "",
    primitives: prims,
  };
}
