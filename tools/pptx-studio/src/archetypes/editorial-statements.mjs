/** Editorial dark-statement and dark-paradigm-shift archetype renderers. */
import { SLIDE_WIDTH_IN } from "../xml-utils.mjs";
import { makeCustomPill, plainText } from "./editorial-helpers.mjs";

/**
 * Archetype 7: Dark Statement (Microsoft IQ dark-contrast thesis card with mint-to-sky gradient headline,
 * 4 separated domain pillars, and a bottom-straddling gradient pill badge).
 */
export function renderDarkStatement(slide, idx, total, theme, { makeFooter }) {
  const prims = [];
  const accentGradient = {
    type: "linear",
    angle: 0,
    stops: [
      { pos: 0, hex: "9EF0B5" },
      { pos: 48, hex: "7DE2D8" },
      { pos: 100, hex: "7CC2FA" },
    ],
  };

  prims.push({
    kind: "text",
    name: "Statement Headline",
    x: 0.60,
    y: 0.88,
    w: SLIDE_WIDTH_IN - 1.20,
    h: 0.88,
    text: plainText(slide.title),
    sizePt: 27.5,
    bold: true,
    fontRole: "display",
    color: "9EF0B5",
    textFill: accentGradient,
    align: "center",
    valign: "middle",
    lineHeight: 1.18,
    animate: { preset: "fade-glide", delayMs: 80, durMs: 460 },
  });

  const cardX = 0.58;
  const cardY = 2.15;
  const cardW = SLIDE_WIDTH_IN - 1.16;
  const cardH = 4.08;
  const cardBottom = cardY + cardH;

  prims.push({
    kind: "shape",
    name: "Statement Card",
    geom: "roundRect",
    cornerRadius: 11000,
    x: cardX,
    y: cardY,
    w: cardW,
    h: cardH,
    fill: "222325",
    border: { hex: "FFFFFF", alpha: 0.06, widthPt: 0.6 },
  });

  if (slide.cardTitle) {
    prims.push({
      kind: "text",
      name: "Statement Card Heading",
      x: 1.20,
      y: cardY + 0.46,
      w: SLIDE_WIDTH_IN - 2.40,
      h: 0.58,
      text: slide.cardTitle,
      sizePt: 25,
      bold: true,
      fontRole: "display",
      color: "9EF0B5",
      textFill: accentGradient,
      align: "center",
      valign: "middle",
      lineHeight: 1.16,
    });
  }

  if (slide.cardBody) {
    prims.push({
      kind: "text",
      name: "Statement Card Body",
      x: 1.15,
      y: cardY + 1.16,
      w: SLIDE_WIDTH_IN - 2.30,
      h: 1.12,
      text: slide.cardBody,
      sizePt: 18,
      fontRole: "body",
      color: "F8FAFC",
      align: "center",
      valign: "top",
      lineHeight: 1.48,
    });
  }

  const pillars = Array.isArray(slide.pillars) && slide.pillars.length > 0
    ? slide.pillars
    : ["리소스 변경", "위험 분석", "운영 조치", "보안 · 정책"];
  const rowX = 1.32;
  const rowW = SLIDE_WIDTH_IN - rowX * 2;
  const colW = rowW / pillars.length;
  const rowY = cardY + 2.60;
  const rowH = 0.58;

  pillars.forEach((label, i) => {
    const x = Number((rowX + i * colW).toFixed(3));
    prims.push({
      kind: "text",
      name: `Statement Pillar ${i + 1}`,
      x,
      y: rowY,
      w: Number(colW.toFixed(3)),
      h: rowH,
      text: String(label),
      sizePt: 17.5,
      fontRole: "body",
      color: "F1F5F9",
      align: "center",
      valign: "middle",
      lineHeight: 1.15,
    });
    if (i > 0) {
      prims.push({
        kind: "shape",
        name: `Statement Pillar Divider ${i}`,
        geom: "rect",
        x: Number((x - 0.008).toFixed(3)),
        y: Number((rowY + 0.07).toFixed(3)),
        w: 0.016,
        h: 0.44,
        fill: { hex: "FFFFFF", alpha: 0.34 },
        border: "none",
      });
    }
  });

  if (slide.pillText) {
    const pillW = 4.10;
    const pillH = 0.58;
    const pillX = Number(((SLIDE_WIDTH_IN - pillW) / 2).toFixed(3));
    const pillY = Number((cardBottom - pillH / 2).toFixed(3));
    prims.push({
      kind: "shape",
      name: "Statement Pill",
      geom: "roundRect",
      cornerRadius: 50000,
      x: pillX,
      y: pillY,
      w: pillW,
      h: pillH,
      fill: accentGradient,
      border: "none",
      shadow: { hex: "000000", alpha: 0.38, blurPt: 14, distPt: 4, angleDeg: 90 },
      text: {
        text: slide.pillText,
        sizePt: 16.5,
        bold: true,
        fontRole: "display",
        color: "0B1220",
        align: "center",
        valign: "middle",
        paddingIn: { l: 0.16, t: 0.02, r: 0.16, b: 0.02 },
      },
    });
  }

  prims.push(...makeFooter(idx + 1, total, slide.footer, true, theme));
  return {
    id: slide.id,
    archetype: slide.archetype,
    dark: true,
    preserveOwnSurface: true,
    background: "000000",
    transition: slide.transition ?? "fade",
    speakerNotes: slide.speakerNotes ?? "",
    primitives: prims,
  };
}

/**
 * Archetype 9: Dark Paradigm Shift (Option B — midnight dark two-row Before -> After
 * comparison echoing Slide 2's mint-to-sky gradient visual grammar).
 */
export function renderDarkParadigmShift(slide, idx, total, theme, { makeFooter }) {
  const prims = [];
  const accentGrad = {
    type: "linear",
    angle: 0,
    stops: [
      { pos: 0, hex: "9EF0B5" },
      { pos: 48, hex: "7DE2D8" },
      { pos: 100, hex: "7CC2FA" },
    ],
  };

  if (slide.eyebrow) {
    prims.push(
      makeCustomPill({
        name: "Shift Eyebrow",
        x: 0.72,
        y: 0.42,
        w: 3.15,
        h: 0.34,
        text: slide.eyebrow,
        fill: { hex: "1E293B", alpha: 0.9 },
        border: { hex: "7DE2D8", alpha: 0.45, widthPt: 0.8 },
        textColor: "7DE2D8",
      }),
    );
  }

  prims.push({
    kind: "text",
    name: "Shift Headline",
    x: 0.72,
    y: 0.84,
    w: SLIDE_WIDTH_IN - 1.44,
    h: 0.62,
    text: plainText(slide.title),
    sizePt: 26,
    bold: true,
    fontRole: "display",
    color: "9EF0B5",
    textFill: accentGrad,
    align: "left",
    valign: "middle",
    lineHeight: 1.15,
    animate: { preset: "fade-glide", delayMs: 80, durMs: 460 },
  });

  const leftX = 0.72;
  const colW = 5.40;
  const rightX = SLIDE_WIDTH_IN - 0.72 - colW;
  const midX = Number(((leftX + colW + rightX) / 2).toFixed(3));

  prims.push({
    kind: "text",
    name: "Shift Left Column Header",
    x: leftX,
    y: 1.62,
    w: colW,
    h: 0.34,
    text: slide.leftColumnTitle ?? "기존 범용 AI 접근의 한계",
    sizePt: 13.5,
    bold: true,
    fontRole: "display",
    color: "94A3B8",
    align: "left",
    valign: "middle",
  });

  prims.push({
    kind: "text",
    name: "Shift Right Column Header",
    x: rightX,
    y: 1.62,
    w: colW,
    h: 0.34,
    text: slide.rightColumnTitle ?? "FDAI의 운영 특화 AI · 온톨로지 접근",
    sizePt: 13.5,
    bold: true,
    fontRole: "display",
    color: "9EF0B5",
    textFill: accentGrad,
    align: "left",
    valign: "middle",
  });

  const rows = (slide.rows ?? []).slice(0, 2);
  const rowH = 2.22;
  const rowGap = 0.30;
  const startY = 2.06;

  rows.forEach((row, rIdx) => {
    const y = Number((startY + rIdx * (rowH + rowGap)).toFixed(3));
    const rightBorderHex = rIdx === 0 ? "6EE7B7" : "7CC2FA";

    prims.push({
      kind: "shape",
      name: `Shift Before Card ${rIdx + 1}`,
      geom: "roundRect",
      cornerRadius: 10000,
      x: leftX,
      y,
      w: colW,
      h: rowH,
      fill: "151922",
      border: { hex: "475569", alpha: 0.45, widthPt: 0.85 },
    });

    if (row.leftSvgKey && row.leftPngKey) {
      prims.push({
        kind: "svg",
        name: `Shift Before Icon ${rIdx + 1}`,
        svgKey: row.leftSvgKey,
        pngKey: row.leftPngKey,
        x: Number((leftX + 0.28).toFixed(3)),
        y: Number((y + 0.34).toFixed(3)),
        w: 0.72,
        h: 0.72,
        alt: row.leftTitle ?? "Before",
      });
    }

    prims.push({
      kind: "text",
      name: `Shift Before Tag ${rIdx + 1}`,
      x: Number((leftX + 1.18).toFixed(3)),
      y: Number((y + 0.28).toFixed(3)),
      w: Number((colW - 1.44).toFixed(3)),
      h: 0.26,
      text: row.leftTag ?? "",
      sizePt: 10,
      bold: true,
      color: "64748B",
      letterSpacingPt: 0.7,
      align: "left",
      valign: "middle",
    });

    prims.push({
      kind: "text",
      name: `Shift Before Title ${rIdx + 1}`,
      x: Number((leftX + 1.18).toFixed(3)),
      y: Number((y + 0.56).toFixed(3)),
      w: Number((colW - 1.44).toFixed(3)),
      h: 0.42,
      text: row.leftTitle ?? "",
      sizePt: 16.5,
      bold: true,
      fontRole: "display",
      color: "CBD5E1",
      align: "left",
      valign: "middle",
    });

    prims.push({
      kind: "text",
      name: `Shift Before Body ${rIdx + 1}`,
      x: Number((leftX + 1.18).toFixed(3)),
      y: Number((y + 1.04).toFixed(3)),
      w: Number((colW - 1.44).toFixed(3)),
      h: 0.96,
      text: row.leftBody ?? "",
      sizePt: 12.2,
      color: "94A3B8",
      align: "left",
      valign: "top",
      lineHeight: 1.48,
    });

    const badgeW = 0.62;
    const badgeH = 0.44;
    prims.push({
      kind: "shape",
      name: `Shift Arrow Badge ${rIdx + 1}`,
      geom: "roundRect",
      cornerRadius: 50000,
      x: Number((midX - badgeW / 2).toFixed(3)),
      y: Number((y + (rowH - badgeH) / 2).toFixed(3)),
      w: badgeW,
      h: badgeH,
      fill: accentGrad,
      border: "none",
      shadow: { hex: "000000", alpha: 0.45, blurPt: 12, distPt: 3, angleDeg: 90 },
      text: {
        text: "→",
        sizePt: 17,
        bold: true,
        color: "0B1220",
        align: "center",
        valign: "middle",
      },
    });

    prims.push({
      kind: "shape",
      name: `Shift After Card ${rIdx + 1}`,
      geom: "roundRect",
      cornerRadius: 10000,
      x: rightX,
      y,
      w: colW,
      h: rowH,
      fill: "142033",
      border: { hex: rightBorderHex, alpha: 0.55, widthPt: 1.1 },
      shadow: { hex: "000000", alpha: 0.35, blurPt: 18, distPt: 6, angleDeg: 90 },
    });

    if (row.rightSvgKey && row.rightPngKey) {
      prims.push({
        kind: "svg",
        name: `Shift After Icon ${rIdx + 1}`,
        svgKey: row.rightSvgKey,
        pngKey: row.rightPngKey,
        x: Number((rightX + 0.28).toFixed(3)),
        y: Number((y + 0.34).toFixed(3)),
        w: 0.72,
        h: 0.72,
        alt: row.rightTitle ?? "FDAI",
      });
    }

    prims.push({
      kind: "text",
      name: `Shift After Tag ${rIdx + 1}`,
      x: Number((rightX + 1.18).toFixed(3)),
      y: Number((y + 0.28).toFixed(3)),
      w: Number((colW - 1.44).toFixed(3)),
      h: 0.26,
      text: row.rightTag ?? "",
      sizePt: 10,
      bold: true,
      color: rightBorderHex,
      letterSpacingPt: 0.7,
      align: "left",
      valign: "middle",
    });

    prims.push({
      kind: "text",
      name: `Shift After Title ${rIdx + 1}`,
      x: Number((rightX + 1.18).toFixed(3)),
      y: Number((y + 0.56).toFixed(3)),
      w: Number((colW - 1.44).toFixed(3)),
      h: 0.42,
      text: row.rightTitle ?? "",
      sizePt: 16.5,
      bold: true,
      fontRole: "display",
      color: "F8FAFC",
      align: "left",
      valign: "middle",
    });

    prims.push({
      kind: "text",
      name: `Shift After Body ${rIdx + 1}`,
      x: Number((rightX + 1.18).toFixed(3)),
      y: Number((y + 1.04).toFixed(3)),
      w: Number((colW - 1.44).toFixed(3)),
      h: 1.02,
      text: row.rightBody ?? "",
      sizePt: 12.0,
      color: "E2E8F0",
      align: "left",
      valign: "top",
      lineHeight: 1.44,
    });
  });

  prims.push(...makeFooter(idx + 1, total, slide.footer, true, theme));
  return {
    id: slide.id,
    archetype: slide.archetype,
    dark: true,
    preserveOwnSurface: true,
    background: {
      type: "linear",
      angle: 135,
      stops: [
        { pos: 0, hex: "05070C" },
        { pos: 60, hex: "0A101D" },
        { pos: 100, hex: "0E172A" },
      ],
    },
    transition: slide.transition ?? "fade",
    speakerNotes: slide.speakerNotes ?? "",
    primitives: prims,
  };
}
