/** Editorial & Keynote contrast archetype renderers (dark-statement, dual-visual-showcase, dark-paradigm-shift, visual-story-split). */
import { SLIDE_WIDTH_IN } from "../xml-utils.mjs";

function plainText(value) {
  if (typeof value === "string") return value;
  if (Array.isArray(value)) {
    return value.map((seg) => (typeof seg === "string" ? seg : (seg?.text ?? ""))).join("");
  }
  return String(value ?? "");
}

function buildTitleRuns(value, { sizePt, bold = true, fontRole = "display", color = "0F172A", accentColor = "0284C7" }) {
  const segs = Array.isArray(value) ? value : [{ text: String(value ?? "") }];
  return segs.map((seg) => {
    if (typeof seg === "string") {
      return { text: seg, sizePt, bold, fontRole, color };
    }
    return {
      text: seg.text ?? "",
      sizePt: seg.sizePt ?? sizePt,
      bold: seg.bold ?? bold,
      fontRole: seg.serif ? "serif" : fontRole,
      color: seg.accent ? accentColor : (seg.color ?? color),
    };
  });
}

function makeCustomPill({ name, x, y, w, h, text, fill, border, textColor, sizePt = 10.5 }) {
  return {
    kind: "shape",
    name,
    geom: "roundRect",
    cornerRadius: 50000,
    x,
    y,
    w,
    h,
    fill,
    border,
    text: {
      runs: [{ text, bold: true, sizePt, color: textColor, letterSpacingPt: 0.6 }],
      align: "center",
      valign: "middle",
      lineHeight: 1.0,
      paddingIn: { l: 0.1, t: 0.02, r: 0.1, b: 0.02 },
    },
  };
}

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
 * Archetype 8: Dual Visual Showcase (Option A — light editorial two-column visual cards
 * with custom SVG illustrations, comparison pill bars, and bottom synthesis banner).
 */
export function renderDualVisualShowcase(slide, idx, total, theme, { makeFooter }) {
  const prims = [];
  const mintBlueGrad = {
    type: "linear",
    angle: 0,
    stops: [
      { pos: 0, hex: "6EE7B7" },
      { pos: 100, hex: "38BDF8" },
    ],
  };

  if (slide.eyebrow) {
    prims.push(
      makeCustomPill({
        name: "Dual Showcase Eyebrow",
        x: 0.72,
        y: 0.42,
        w: 3.15,
        h: 0.34,
        text: slide.eyebrow,
        fill: { hex: "E0F2FE", alpha: 0.92 },
        border: { hex: "7DD3FC", alpha: 0.85, widthPt: 0.8 },
        textColor: "0369A1",
      }),
    );
  }

  prims.push({
    kind: "text",
    name: "Dual Showcase Title",
    x: 0.72,
    y: 0.84,
    w: SLIDE_WIDTH_IN - 1.44,
    h: 0.62,
    runs: buildTitleRuns(slide.title, {
      sizePt: 27,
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

  const cards = (slide.cards ?? []).slice(0, 2);
  const gap = 0.34;
  const cardW = Number(((SLIDE_WIDTH_IN - 1.44 - gap) / 2).toFixed(3));
  const cardY = 1.62;
  const cardH = 4.58;

  cards.forEach((card, i) => {
    const x = Number((0.72 + i * (cardW + gap)).toFixed(3));
    const accentHex = i === 0 ? "059669" : "2563EB";
    const chipBg = i === 0 ? "ECFDF5" : "EFF6FF";
    const chipBorder = i === 0 ? "6EE7B7" : "93C5FD";

    prims.push({
      kind: "shape",
      name: `Dual Card ${i + 1}`,
      geom: "roundRect",
      cornerRadius: 8500,
      x,
      y: cardY,
      w: cardW,
      h: cardH,
      fill: "FFFFFF",
      border: { hex: "CBD5E1", alpha: 0.8, widthPt: 0.85 },
      shadow: { hex: "0F172A", alpha: 0.08, blurPt: 18, distPt: 6, angleDeg: 90 },
    });

    if (card.svgKey && card.pngKey) {
      const imgW = Number((cardW - 0.40).toFixed(3));
      const imgH = Number((imgW * (210 / 560)).toFixed(3));
      prims.push({
        kind: "svg",
        name: `Dual Card Visual ${i + 1}`,
        svgKey: card.svgKey,
        pngKey: card.pngKey,
        x: Number((x + 0.20).toFixed(3)),
        y: Number((cardY + 0.20).toFixed(3)),
        w: imgW,
        h: imgH,
        alt: card.title ?? `Visual ${i + 1}`,
      });
    }

    prims.push({
      kind: "text",
      name: `Dual Card Title ${i + 1}`,
      x: Number((x + 0.26).toFixed(3)),
      y: Number((cardY + 2.38).toFixed(3)),
      w: Number((cardW - 0.52).toFixed(3)),
      h: 0.42,
      text: card.title ?? "",
      sizePt: 17.5,
      bold: true,
      fontRole: "display",
      color: "0F172A",
      align: "left",
      valign: "middle",
      lineHeight: 1.15,
    });

    prims.push({
      kind: "text",
      name: `Dual Card Body ${i + 1}`,
      x: Number((x + 0.26).toFixed(3)),
      y: Number((cardY + 2.84).toFixed(3)),
      w: Number((cardW - 0.52).toFixed(3)),
      h: 1.06,
      text: card.body ?? "",
      sizePt: 12.2,
      fontRole: "body",
      color: "334155",
      align: "left",
      valign: "top",
      lineHeight: 1.44,
    });

    if (card.fromLabel && card.toLabel) {
      const barY = Number((cardY + 3.98).toFixed(3));
      const chipW = Number(((cardW - 0.52 - 0.42) / 2).toFixed(3));
      prims.push({
        kind: "shape",
        name: `Dual Card From Chip ${i + 1}`,
        geom: "roundRect",
        cornerRadius: 40000,
        x: Number((x + 0.26).toFixed(3)),
        y: barY,
        w: chipW,
        h: 0.38,
        fill: "F1F5F9",
        border: { hex: "CBD5E1", alpha: 0.9, widthPt: 0.7 },
        text: {
          text: card.fromLabel,
          sizePt: 11,
          bold: false,
          color: "64748B",
          align: "center",
          valign: "middle",
        },
      });
      prims.push({
        kind: "text",
        name: `Dual Card Arrow ${i + 1}`,
        x: Number((x + 0.26 + chipW + 0.04).toFixed(3)),
        y: barY,
        w: 0.34,
        h: 0.38,
        text: "→",
        sizePt: 14,
        bold: true,
        color: accentHex,
        align: "center",
        valign: "middle",
      });
      prims.push({
        kind: "shape",
        name: `Dual Card To Chip ${i + 1}`,
        geom: "roundRect",
        cornerRadius: 40000,
        x: Number((x + 0.26 + chipW + 0.42).toFixed(3)),
        y: barY,
        w: chipW,
        h: 0.38,
        fill: chipBg,
        border: { hex: chipBorder, alpha: 0.95, widthPt: 0.9 },
        text: {
          text: card.toLabel,
          sizePt: 11.2,
          bold: true,
          color: accentHex,
          align: "center",
          valign: "middle",
        },
      });
    }
  });

  if (slide.bannerText) {
    prims.push({
      kind: "shape",
      name: "Dual Synthesis Banner",
      geom: "roundRect",
      cornerRadius: 18000,
      x: 0.72,
      y: 6.38,
      w: SLIDE_WIDTH_IN - 1.44,
      h: 0.56,
      fill: "0F172A",
      border: "none",
      shadow: { hex: "0F172A", alpha: 0.14, blurPt: 12, distPt: 4, angleDeg: 90 },
      text: {
        runs: [
          {
            text: `${slide.bannerTag ?? "FDAI 핵심 구조"}   `,
            sizePt: 12.5,
            bold: true,
            fontRole: "display",
            color: "6EE7B7",
            fill: mintBlueGrad,
          },
          {
            text: slide.bannerText,
            sizePt: 12.8,
            bold: false,
            fontRole: "body",
            color: "F8FAFC",
          },
        ],
        align: "center",
        valign: "middle",
      },
    });
  }

  prims.push(...makeFooter(idx + 1, total, slide.footer, false, theme));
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

/**
 * Archetype 10: Visual Story Split (Option C — asymmetric left full-height hero infographic
 * paired with three clean right-hand editorial insight cards).
 */
export function renderVisualStorySplit(slide, idx, total, theme, { makeFooter }) {
  const prims = [];

  if (slide.eyebrow) {
    prims.push(
      makeCustomPill({
        name: "Visual Story Eyebrow",
        x: 0.72,
        y: 0.42,
        w: 2.95,
        h: 0.34,
        text: slide.eyebrow,
        fill: { hex: "ECFDF5", alpha: 0.95 },
        border: { hex: "6EE7B7", alpha: 0.9, widthPt: 0.8 },
        textColor: "047857",
      }),
    );
  }

  prims.push({
    kind: "text",
    name: "Visual Story Headline",
    x: 0.72,
    y: 0.84,
    w: SLIDE_WIDTH_IN - 1.44,
    h: 0.60,
    runs: buildTitleRuns(slide.title, {
      sizePt: 27,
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

  const heroX = 0.72;
  const heroY = 1.66;
  const heroW = 6.80;
  const heroH = 5.00;

  prims.push({
    kind: "shape",
    name: "Visual Story Hero Shadow",
    geom: "roundRect",
    cornerRadius: 7200,
    x: heroX,
    y: heroY,
    w: heroW,
    h: heroH,
    fill: "0B1220",
    border: { hex: "CBD5E1", alpha: 0.4, widthPt: 0.75 },
    shadow: { hex: "0F172A", alpha: 0.16, blurPt: 22, distPt: 8, angleDeg: 90 },
  });

  if (slide.heroSvgKey && slide.heroPngKey) {
    prims.push({
      kind: "svg",
      name: "Visual Story Hero Infographic",
      svgKey: slide.heroSvgKey,
      pngKey: slide.heroPngKey,
      x: heroX,
      y: heroY,
      w: heroW,
      h: heroH,
      alt: "AlphaGo specialized deep learning and ontology reasoning architecture",
    });
  }

  const cards = (slide.cards ?? []).slice(0, 3);
  const rightX = 7.82;
  const rightW = Number((SLIDE_WIDTH_IN - 0.72 - rightX).toFixed(3));
  const gap = 0.22;
  const cardH = Number(((heroH - gap * 2) / 3).toFixed(3));

  cards.forEach((card, i) => {
    const y = Number((heroY + i * (cardH + gap)).toFixed(3));
    const badgeColor = i === 0 ? "059669" : (i === 1 ? "2563EB" : "0F172A");

    prims.push({
      kind: "shape",
      name: `Story Card ${i + 1}`,
      geom: "roundRect",
      cornerRadius: 11000,
      x: rightX,
      y,
      w: rightW,
      h: cardH,
      fill: "FFFFFF",
      border: { hex: "CBD5E1", alpha: 0.85, widthPt: 0.85 },
      shadow: { hex: "0F172A", alpha: 0.06, blurPt: 14, distPt: 4, angleDeg: 90 },
    });

    if (card.svgKey && card.pngKey) {
      prims.push({
        kind: "svg",
        name: `Story Card Icon ${i + 1}`,
        svgKey: card.svgKey,
        pngKey: card.pngKey,
        x: Number((rightX + 0.22).toFixed(3)),
        y: Number((y + 0.26).toFixed(3)),
        w: 0.56,
        h: 0.56,
        alt: card.title ?? `Insight ${i + 1}`,
      });
    }

    prims.push({
      kind: "text",
      name: `Story Card Kicker ${i + 1}`,
      x: Number((rightX + 0.92).toFixed(3)),
      y: Number((y + 0.16).toFixed(3)),
      w: Number((rightW - 1.12).toFixed(3)),
      h: 0.24,
      text: card.kicker ?? "",
      sizePt: 9.8,
      bold: true,
      color: badgeColor,
      letterSpacingPt: 0.5,
      align: "left",
      valign: "middle",
    });

    prims.push({
      kind: "text",
      name: `Story Card Title ${i + 1}`,
      x: Number((rightX + 0.92).toFixed(3)),
      y: Number((y + 0.40).toFixed(3)),
      w: Number((rightW - 1.12).toFixed(3)),
      h: 0.34,
      text: card.title ?? "",
      sizePt: 14.0,
      bold: true,
      fontRole: "display",
      color: "0F172A",
      align: "left",
      valign: "middle",
    });

    prims.push({
      kind: "text",
      name: `Story Card Body ${i + 1}`,
      x: Number((rightX + 0.92).toFixed(3)),
      y: Number((y + 0.78).toFixed(3)),
      w: Number((rightW - 1.12).toFixed(3)),
      h: 0.66,
      text: card.body ?? "",
      sizePt: 11.2,
      color: "475569",
      align: "left",
      valign: "top",
      lineHeight: 1.4,
    });
  });

  prims.push(...makeFooter(idx + 1, total, slide.footer, false, theme));
  return {
    id: slide.id,
    archetype: slide.archetype,
    dark: false,
    preserveOwnSurface: true,
    background: {
      type: "linear",
      angle: 160,
      stops: [
        { pos: 0, hex: "FFFFFF" },
        { pos: 100, hex: "F8FAFC" },
      ],
    },
    transition: slide.transition ?? "fade",
    speakerNotes: slide.speakerNotes ?? "",
    primitives: prims,
  };
}
