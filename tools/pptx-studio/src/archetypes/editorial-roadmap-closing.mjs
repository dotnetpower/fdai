/** Editorial roadmap-lanes and closing slide archetype renderers. */
import { SLIDE_WIDTH_IN } from "../xml-utils.mjs";
import { buildTitleRuns, makeCustomPill, plainText } from "./editorial-helpers.mjs";

/**
 * Archetype 11: 4-Stage Hybrid Roadmap Lanes (left phase badges connected by a vertical spine,
 * right single-lane summaries or 3-column build pillar mini-cards, and bottom executive callout bar).
 */
export function renderRoadmapLanes(slide, idx, total, theme, { makeFooter }) {
  const prims = [
    {
      kind: "shape",
      name: "Roadmap Ambient Glow",
      geom: "ellipse",
      x: 6.9,
      y: 0.0,
      w: 6.2,
      h: 5.0,
      fill: {
        type: "radial",
        stops: [
          { pos: 0, hex: "38BDF8", alpha: 0.11 },
          { pos: 60, hex: "0EA5E9", alpha: 0.04 },
          { pos: 100, hex: "F8FAFC", alpha: 0.0 },
        ],
      },
      border: "none",
    },
  ];

  const marginX = 0.72;
  const usableW = Number((SLIDE_WIDTH_IN - marginX * 2).toFixed(3));

  if (slide.eyebrow) {
    prims.push(
      makeCustomPill({
        name: "Roadmap Eyebrow",
        x: marginX,
        y: 0.38,
        w: 3.45,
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
    name: "Roadmap Title",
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

  if (slide.subtitle) {
    prims.push({
      kind: "text",
      name: "Roadmap Subtitle",
      x: marginX,
      y: 1.38,
      w: usableW,
      h: 0.34,
      text: slide.subtitle,
      sizePt: 13,
      color: "475569",
      align: "left",
      valign: "middle",
      lineHeight: 1.3,
      animate: { preset: "fade-glide", delayMs: 140, durMs: 440 },
    });
  }

  const lanes = (slide.lanes ?? []).slice(0, 4);
  const stageW = 2.1;
  const colGap = 0.22;
  const contentX = Number((marginX + stageW + colGap).toFixed(3));
  const contentW = Number((usableW - stageW - colGap).toFixed(3));
  const gapY = 0.14;

  // Compute row geometry first so we can draw a clean vertical spine linking all stages
  let cursorY = 1.88;
  const rowRects = lanes.map((lane) => {
    const isMulti = Array.isArray(lane.cards) && lane.cards.length > 0;
    const h = isMulti ? 1.44 : 0.84;
    const rect = { y: Number(cursorY.toFixed(3)), h, isMulti };
    cursorY += h + gapY;
    return rect;
  });

  if (rowRects.length >= 2) {
    const spineStart = Number((rowRects[0].y + rowRects[0].h / 2).toFixed(3));
    const lastRect = rowRects[rowRects.length - 1];
    const spineEnd = Number((lastRect.y + lastRect.h / 2).toFixed(3));
    prims.push({
      kind: "shape",
      name: "Roadmap Stage Spine",
      geom: "rect",
      x: Number((marginX + stageW / 2 - 0.015).toFixed(3)),
      y: spineStart,
      w: 0.03,
      h: Number((spineEnd - spineStart).toFixed(3)),
      fill: "CBD5E1",
      border: "none",
    });
  }

  lanes.forEach((lane, i) => {
    const { y: rowY, h: rowH, isMulti } = rowRects[i];
    const highlight = Boolean(lane.highlight);
    const delayMs = 200 + i * 90;

    // Left stage badge card
    prims.push({
      kind: "shape",
      name: `Roadmap Stage ${i + 1}`,
      geom: "roundRect",
      cornerRadius: 8500,
      x: marginX,
      y: rowY,
      w: stageW,
      h: rowH,
      fill: highlight
        ? {
            type: "linear",
            angle: 135,
            stops: [
              { pos: 0, hex: "0284C7" },
              { pos: 100, hex: "1D4ED8" },
            ],
          }
        : "F1F5F9",
      border: highlight ? "none" : { hex: "CBD5E1", alpha: 0.9, widthPt: 0.9 },
      shadow: highlight
        ? { hex: "0284C7", alpha: 0.22, blurPt: 14, distPt: 4, angleDeg: 90 }
        : { hex: "0F172A", alpha: 0.04, blurPt: 10, distPt: 2, angleDeg: 90 },
      animate: { preset: "fade-glide", delayMs, durMs: 420 },
    });

    const stageParagraphs = [
      {
        runs: [
          {
            text: lane.step ?? `STEP 0${i + 1}`,
            sizePt: 9.5,
            bold: true,
            color: highlight ? "BAE6FD" : "0369A1",
            letterSpacingPt: 0.8,
          },
        ],
        align: "center",
        lineHeight: 1.15,
        spaceAfterPt: 3,
      },
      {
        runs: [
          {
            text: lane.stage ?? "",
            sizePt: 13,
            bold: true,
            fontRole: "display",
            color: highlight ? "FFFFFF" : "0F172A",
          },
        ],
        align: "center",
        lineHeight: 1.2,
        spaceAfterPt: lane.caption ? 3 : 0,
      },
    ];
    if (lane.caption) {
      stageParagraphs.push({
        runs: [
          {
            text: lane.caption,
            sizePt: 9.5,
            color: highlight ? "E0F2FE" : "64748B",
          },
        ],
        align: "center",
        lineHeight: 1.15,
      });
    }

    prims.push({
      kind: "text",
      name: `Roadmap Stage Label ${i + 1}`,
      x: Number((marginX + 0.1).toFixed(3)),
      y: Number((rowY + 0.06).toFixed(3)),
      w: Number((stageW - 0.2).toFixed(3)),
      h: Number((rowH - 0.12).toFixed(3)),
      paragraphs: stageParagraphs,
      align: "center",
      valign: "middle",
    });

    // Right content: either 3-column mini-cards or a single wide lane card
    if (isMulti) {
      const cards = lane.cards.slice(0, 3);
      const cardGap = 0.16;
      const cardW = Number(((contentW - cardGap * (cards.length - 1)) / cards.length).toFixed(3));
      cards.forEach((card, ci) => {
        const cx = Number((contentX + ci * (cardW + cardGap)).toFixed(3));
        prims.push({
          kind: "shape",
          name: `Roadmap Pillar Card ${i + 1}-${ci + 1}`,
          geom: "roundRect",
          cornerRadius: 8500,
          x: cx,
          y: rowY,
          w: cardW,
          h: rowH,
          fill: "FFFFFF",
          border: { hex: "CBD5E1", alpha: 0.85, widthPt: 0.85 },
          shadow: { hex: "0F172A", alpha: 0.06, blurPt: 14, distPt: 4, angleDeg: 90 },
          animate: { preset: "fade-glide", delayMs: delayMs + ci * 60, durMs: 420 },
        });

        prims.push(
          makeCustomPill({
            name: `Roadmap Pillar Num ${i + 1}-${ci + 1}`,
            x: Number((cx + 0.16).toFixed(3)),
            y: Number((rowY + 0.15).toFixed(3)),
            w: 0.3,
            h: 0.28,
            text: card.badge ?? String(ci + 1),
            fill: "E0F2FE",
            border: { hex: "7DD3FC", alpha: 0.9, widthPt: 0.7 },
            textColor: "0369A1",
            sizePt: 9.5,
          }),
        );

        prims.push({
          kind: "text",
          name: `Roadmap Pillar Title ${i + 1}-${ci + 1}`,
          x: Number((cx + 0.54).toFixed(3)),
          y: Number((rowY + 0.13).toFixed(3)),
          w: Number((cardW - 0.68).toFixed(3)),
          h: 0.32,
          text: card.title ?? "",
          sizePt: 12,
          bold: true,
          fontRole: "display",
          color: "0F172A",
          align: "left",
          valign: "middle",
        });

        prims.push({
          kind: "text",
          name: `Roadmap Pillar Detail ${i + 1}-${ci + 1}`,
          x: Number((cx + 0.16).toFixed(3)),
          y: Number((rowY + 0.52).toFixed(3)),
          w: Number((cardW - 0.32).toFixed(3)),
          h: Number((rowH - 0.62).toFixed(3)),
          text: card.detail ?? "",
          sizePt: 10.5,
          color: "475569",
          align: "left",
          valign: "top",
          lineHeight: 1.4,
        });
      });
    } else {
      prims.push({
        kind: "shape",
        name: `Roadmap Lane Card ${i + 1}`,
        geom: "roundRect",
        cornerRadius: 8500,
        x: contentX,
        y: rowY,
        w: contentW,
        h: rowH,
        fill: highlight ? "F0F9FF" : "FFFFFF",
        border: highlight
          ? { hex: "7DD3FC", alpha: 0.95, widthPt: 1.0 }
          : { hex: "CBD5E1", alpha: 0.85, widthPt: 0.85 },
        shadow: highlight
          ? { hex: "0284C7", alpha: 0.09, blurPt: 14, distPt: 4, angleDeg: 90 }
          : { hex: "0F172A", alpha: 0.05, blurPt: 12, distPt: 3, angleDeg: 90 },
        animate: { preset: "fade-glide", delayMs: delayMs + 40, durMs: 420 },
      });

      prims.push({
        kind: "text",
        name: `Roadmap Lane Title ${i + 1}`,
        x: Number((contentX + 0.24).toFixed(3)),
        y: Number((rowY + 0.1).toFixed(3)),
        w: 2.42,
        h: Number((rowH - 0.2).toFixed(3)),
        text: lane.title ?? "",
        sizePt: 13,
        bold: true,
        fontRole: "display",
        color: highlight ? "0369A1" : "0F172A",
        align: "left",
        valign: "middle",
        lineHeight: 1.2,
      });

      prims.push({
        kind: "shape",
        name: `Roadmap Lane Divider ${i + 1}`,
        geom: "rect",
        x: Number((contentX + 2.76).toFixed(3)),
        y: Number((rowY + 0.18).toFixed(3)),
        w: 0.016,
        h: Number((rowH - 0.36).toFixed(3)),
        fill: highlight ? "BAE6FD" : "E2E8F0",
        border: "none",
      });

      prims.push({
        kind: "text",
        name: `Roadmap Lane Detail ${i + 1}`,
        x: Number((contentX + 2.96).toFixed(3)),
        y: Number((rowY + 0.08).toFixed(3)),
        w: Number((contentW - 3.16).toFixed(3)),
        h: Number((rowH - 0.16).toFixed(3)),
        text: lane.detail ?? "",
        sizePt: 11.5,
        color: "334155",
        align: "left",
        valign: "middle",
        lineHeight: 1.38,
      });
    }
  });

  // Bottom executive summary callout bar (up to 2 pills)
  const callouts = (slide.callouts ?? []).slice(0, 2);
  if (callouts.length > 0) {
    const barGap = 0.24;
    const barW = Number(((usableW - barGap * (callouts.length - 1)) / callouts.length).toFixed(3));
    const barY = 6.42;
    const barH = 0.48;
    callouts.forEach((badge, bi) => {
      const bx = Number((marginX + bi * (barW + barGap)).toFixed(3));
      const isAccent = bi === 1;
      prims.push({
        kind: "shape",
        name: `Roadmap Callout ${bi + 1}`,
        geom: "roundRect",
        cornerRadius: 8500,
        x: bx,
        y: barY,
        w: barW,
        h: barH,
        fill: isAccent ? "EFF6FF" : "F8FAFC",
        border: isAccent
          ? { hex: "93C5FD", alpha: 0.95, widthPt: 0.9 }
          : { hex: "CBD5E1", alpha: 0.9, widthPt: 0.85 },
        animate: { preset: "fade-glide", delayMs: 560 + bi * 80, durMs: 400 },
      });

      prims.push(
        makeCustomPill({
          name: `Roadmap Callout Tag ${bi + 1}`,
          x: Number((bx + 0.14).toFixed(3)),
          y: Number((barY + 0.1).toFixed(3)),
          w: 1.16,
          h: 0.28,
          text: badge.label ?? "",
          fill: isAccent ? "0284C7" : "0F172A",
          border: "none",
          textColor: "FFFFFF",
          sizePt: 8.5,
        }),
      );

      prims.push({
        kind: "text",
        name: `Roadmap Callout Value ${bi + 1}`,
        x: Number((bx + 1.42).toFixed(3)),
        y: Number((barY + 0.04).toFixed(3)),
        w: Number((barW - 1.56).toFixed(3)),
        h: Number((barH - 0.08).toFixed(3)),
        text: badge.value ?? "",
        sizePt: 10.5,
        color: isAccent ? "0C4A6E" : "1E293B",
        align: "left",
        valign: "middle",
        lineHeight: 1.25,
      });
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

/**
 * Archetype 12: Closing / Thank You Slide (template full-bleed closing background image with serene
 * top-left headline + brand lockup leaving right/bottom 3D hero artwork unobstructed, plus clean fallback).
 */
export function renderClosing(slide, idx, total, theme) {
  const hasSlideBgImg = Boolean(slide.backgroundImage?.dataUrl || slide.backgroundImage?.path);
  const hasThemeBgImg = Boolean(
    theme.surfaces?.closingBackgroundImage?.dataUrl && theme.layout?.useClosingBackgroundImage !== false,
  );
  const hasClosingBgImg = hasSlideBgImg || hasThemeBgImg;
  const closingBgKey = hasSlideBgImg
    ? `slide-bg-${slide.id}`
    : hasThemeBgImg
      ? "closing-bg-image"
      : null;

  const dark =
    hasSlideBgImg && typeof slide.backgroundImage?.closingDark === "boolean"
      ? slide.backgroundImage.closingDark
      : Boolean(theme.layout?.closingDark ?? false);

  const primaryColor = dark ? "F8FAFC" : "0F172A";
  const accentColor = dark ? "7CC2FA" : "0284C7";
  const secondaryColor = dark ? "CBD5E1" : "475569";

  const prims = [];

  if (!hasClosingBgImg) {
    // Clean Keynote fallback ambient canvas when no external template closing artwork is active
    prims.push(
      {
        kind: "shape",
        name: "Closing Glow Primary",
        geom: "ellipse",
        x: 6.4,
        y: 2.0,
        w: 6.6,
        h: 5.4,
        fill: {
          type: "radial",
          stops: [
            { pos: 0, hex: "38BDF8", alpha: 0.24 },
            { pos: 52, hex: "2563EB", alpha: 0.1 },
            { pos: 100, hex: "F8FAFC", alpha: 0.0 },
          ],
        },
        border: "none",
      },
      {
        kind: "shape",
        name: "Closing Glow Secondary",
        geom: "ellipse",
        x: 8.8,
        y: 0.2,
        w: 4.3,
        h: 4.3,
        fill: {
          type: "radial",
          stops: [
            { pos: 0, hex: "818CF8", alpha: 0.16 },
            { pos: 60, hex: "60A5FA", alpha: 0.05 },
            { pos: 100, hex: "F8FAFC", alpha: 0.0 },
          ],
        },
        border: "none",
      },
    );
  }

  const leftX = 0.72;
  const closingTitleLen = plainText(slide.title ?? "Thank you").length;
  prims.push({
    kind: "text",
    name: "Closing Headline",
    x: leftX,
    y: 0.56,
    w: 5.9,
    h: 1.38,
    runs: buildTitleRuns(slide.title ?? "Thank you", {
      sizePt: closingTitleLen > 16 ? 32 : 44,
      bold: true,
      fontRole: "display",
      color: primaryColor,
      accentColor,
    }),
    align: "left",
    valign: "top",
    lineHeight: 1.12,
    animate: { preset: "fade-glide", delayMs: 60, durMs: 460 },
  });

  let nextY = 1.98;
  if (slide.brandSubtitle) {
    prims.push({
      kind: "text",
      name: "Closing Brand Subtitle",
      x: leftX,
      y: nextY,
      w: 5.4,
      h: 0.38,
      text: slide.brandSubtitle,
      sizePt: 15,
      bold: true,
      fontRole: "display",
      color: accentColor,
      align: "left",
      valign: "top",
      lineHeight: 1.2,
      animate: { preset: "fade-glide", delayMs: 140, durMs: 440 },
    });
    nextY += 0.44;
  }

  const subtitleText = plainText(slide.subtitle).trim();
  if (subtitleText) {
    prims.push({
      kind: "text",
      name: "Closing Subtitle",
      x: leftX,
      y: nextY,
      w: 5.9,
      h: 0.44,
      text: subtitleText,
      sizePt: 12.5,
      color: secondaryColor,
      align: "left",
      valign: "top",
      lineHeight: 1.4,
      animate: { preset: "fade-glide", delayMs: 200, durMs: 440 },
    });
    nextY += 0.54;
  }

  const brandLogoKey = String(slide.brandLogoKey ?? "").trim();
  if (brandLogoKey) {
    prims.push({
      kind: "image",
      name: "Closing Brand Logo",
      pngKey: brandLogoKey,
      alt: String(slide.brandLogoAlt ?? "Microsoft").trim(),
      fit: "contain",
      x: leftX,
      y: Number(Math.max(nextY + 0.04, 2.48).toFixed(3)),
      w: 1.42,
      h: 0.305,
      animate: { preset: "fade-glide", delayMs: 260, durMs: 420 },
    });
  }

  const fallbackBg = dark
    ? {
        type: "linear",
        angle: 135,
        stops: [
          { pos: 0, hex: "071124" },
          { pos: 100, hex: "0F172A" },
        ],
      }
    : {
        type: "linear",
        angle: 145,
        stops: [
          { pos: 0, hex: "FFFFFF" },
          { pos: 100, hex: "F1F5F9" },
        ],
      };

  return {
    id: slide.id,
    archetype: slide.archetype,
    dark,
    preserveOwnSurface: true,
    background: closingBgKey
      ? { type: "image", mediaKey: closingBgKey, fallbackFill: fallbackBg }
      : fallbackBg,
    transition: slide.transition ?? "fade",
    speakerNotes: slide.speakerNotes ?? "",
    primitives: prims,
  };
}
