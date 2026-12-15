/** Editorial dual-visual-showcase and visual-story-split archetype renderers. */
import { SLIDE_WIDTH_IN } from "../xml-utils.mjs";
import { renderDualNativeVisual } from "./dual-visual-diagrams.mjs";
import { buildTitleRuns, makeCustomPill } from "./editorial-helpers.mjs";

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

    const imgW = Number((cardW - 0.40).toFixed(3));
    const imgH = Number((imgW * (210 / 560)).toFixed(3));
    const renderedNative = card.nativeVisual
      ? renderDualNativeVisual(
        card.nativeVisual,
        { x: Number((x + 0.20).toFixed(3)), y: Number((cardY + 0.20).toFixed(3)), w: imgW, h: imgH },
        prims,
      )
      : false;
    if (!renderedNative && card.svgKey && card.pngKey) {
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
