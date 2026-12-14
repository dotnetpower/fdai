/** Bento KPI and UI showcase slide archetype renderers. */
import { SLIDE_WIDTH_IN, makeFooter, makePill, normalizeRuns } from "./shared.mjs";

export function renderBentoKpi(slide, idx, total, theme) {
  const prims = [
    // Morph destinations matching Slide 2 ("!!morph-orb", "!!morph-pill", "!!morph-rule")
    {
      kind: "shape",
      name: "!!morph-orb",
      geom: "ellipse",
      x: 10.8,
      y: -1.1,
      w: 3.4,
      h: 3.4,
      fill: {
        type: "radial",
        stops: [
          { pos: 0, hex: theme.palette.accent2, alpha: 0.14 },
          { pos: 45, hex: theme.palette.accent3, alpha: 0.05 },
          { pos: 72, hex: "F8FAFC", alpha: 0.0 },
          { pos: 100, hex: "F8FAFC", alpha: 0.0 },
        ],
      },
      border: "none",
    },
    makePill(
      "!!morph-pill",
      0.72,
      0.56,
      2.65,
      0.34,
      slide.eyebrow ?? "01 ARCHITECTURE",
      false,
      theme,
    ),
    {
      kind: "shape",
      name: "!!morph-rule",
      geom: "roundRect",
      cornerRadius: 50000,
      x: 0.72,
      y: 1.04,
      w: 0.72,
      h: 0.055,
      fill: {
        type: "linear",
        angle: 0,
        stops: [
          { pos: 0, hex: theme.palette.accent1 },
          { pos: 100, hex: theme.palette.accent2 },
        ],
      },
      border: "none",
    },
    {
      kind: "text",
      name: "Bento Headline",
      x: 0.72,
      y: 1.18,
      w: 11.8,
      h: 0.9,
      runs: normalizeRuns(slide.title, theme.text.onLightAccent),
      fontRole: "display",
      sizePt: 30,
      bold: true,
      color: theme.text.onLightPrimary,
      lineHeight: 1.08,
      valign: "top",
    },
    {
      kind: "text",
      name: "Bento Subtitle",
      x: 0.72,
      y: 2.02,
      w: 10.6,
      h: 0.52,
      runs: normalizeRuns(slide.subtitle, theme.text.onLightAccent, false),
      fontRole: "body",
      sizePt: 14,
      color: theme.text.onLightSecondary,
      lineHeight: 1.32,
      valign: "top",
    },
  ];

  // 3 grouped Glass Bento Cards (movable as single groups in PowerPoint!)
  const cards = slide.cards ?? [];
  const gap = 0.28;
  const startX = 0.72;
  const totalW = SLIDE_WIDTH_IN - startX * 2;
  const cardW = (totalW - gap * (cards.length - 1)) / Math.max(1, cards.length);
  const cardY = 2.74;
  const cardH = 3.92;

  cards.forEach((card, i) => {
    const cx = startX + i * (cardW + gap);
    const slotKey = card.accentSlot ? `accent${card.accentSlot}` : (i === 0 ? "accent1" : i === 1 ? "accent2" : "accent3");
    const accentHex = card.accentHex ?? theme.palette[slotKey] ?? theme.palette.accent1;
    const groupChildren = [
      {
        kind: "shape",
        name: `Bento Card Bg ${i + 1}`,
        geom: "roundRect",
        cornerRadius: theme.layout?.cardRadius ?? 7500,
        x: cx,
        y: cardY,
        w: cardW,
        h: cardH,
        fill: theme.surfaces.lightCard,
        border: { ...theme.surfaces.lightCardBorder, widthPt: 0.65 },
        shadow: theme.shadows.cardLight,
      },
      // Icon badge container
      {
        kind: "shape",
        name: `Bento Icon Badge ${i + 1}`,
        geom: "roundRect",
        cornerRadius: 18000,
        x: cx + 0.3,
        y: cardY + 0.3,
        w: 0.62,
        h: 0.62,
        fill: { hex: accentHex, alpha: 0.12 },
        border: { hex: accentHex, alpha: 0.25, widthPt: 0.75 },
      },
    ];

    if (card.svgKey) {
      groupChildren.push({
        kind: "svg",
        name: `Bento Icon ${i + 1}`,
        x: cx + 0.43,
        y: cardY + 0.43,
        w: 0.36,
        h: 0.36,
        svgKey: card.svgKey,
        pngKey: card.pngKey,
        alt: card.kicker ?? card.title,
      });
    }

    groupChildren.push(
      {
        kind: "text",
        name: `Bento Kicker ${i + 1}`,
        x: cx + 1.06,
        y: cardY + 0.44,
        w: cardW - 1.32,
        h: 0.34,
        runs: [{ text: card.kicker ?? "", sizePt: 10.5, bold: true, color: accentHex, letterSpacingPt: 0.4 }],
        align: "left",
        valign: "middle",
        lineHeight: 1.0,
      },
      {
        kind: "text",
        name: `Bento Metric ${i + 1}`,
        x: cx + 0.3,
        y: cardY + 1.12,
        w: cardW - 0.6,
        h: 0.88,
        runs: [{ text: card.metric ?? "", sizePt: 40, bold: true, color: theme.text.onLightPrimary, fontRole: "display" }],
        align: "left",
        valign: "middle",
        lineHeight: 0.96,
      },
      {
        kind: "text",
        name: `Bento Title ${i + 1}`,
        x: cx + 0.3,
        y: cardY + 2.08,
        w: cardW - 0.6,
        h: 0.46,
        runs: [{ text: card.title ?? "", sizePt: 15.5, bold: true, color: theme.text.onLightPrimary }],
        align: "left",
        valign: "top",
        lineHeight: 1.18,
      },
      {
        kind: "text",
        name: `Bento Body ${i + 1}`,
        x: cx + 0.3,
        y: cardY + 2.6,
        w: cardW - 0.6,
        h: 1.08,
        runs: [{ text: card.body ?? "", sizePt: 12.5, color: theme.text.onLightSecondary }],
        align: "left",
        valign: "top",
        lineHeight: 1.42,
      },
    );

    prims.push({
      kind: "group",
      name: `Bento Card Group ${i + 1}`,
      x: cx,
      y: cardY,
      w: cardW,
      h: cardH,
      animate: { preset: "fade-glide", delayMs: 120 + i * 110, durMs: 460 },
      children: groupChildren,
    });
  });

  prims.push(...makeFooter(idx + 1, total, slide.footer, false, theme));
  return {
    id: slide.id,
    archetype: slide.archetype,
    dark: false,
    background: theme.surfaces.lightCanvas,
    transition: slide.transition ?? "morph",
    speakerNotes: slide.speakerNotes ?? "",
    primitives: prims,
  };
}

export function renderUiShowcase(slide, idx, total, theme) {
  const prims = [
    // Subtle decorative ambient light behind the UI frame
    {
      kind: "shape",
      name: "Showcase Glow",
      geom: "ellipse",
      x: 5.4,
      y: 0.4,
      w: 7.8,
      h: 6.8,
      fill: {
        type: "radial",
        stops: [
          { pos: 0, hex: theme.palette.accent3, alpha: 0.22 },
          { pos: 55, hex: theme.palette.accent2, alpha: 0.08 },
          { pos: 100, hex: "F8FAFC", alpha: 0.0 },
        ],
      },
      border: "none",
    },
    makePill(
      "Showcase Pill",
      0.72,
      0.66,
      3.25,
      0.36,
      slide.eyebrow ?? "02 LIVE CONSOLE",
      false,
      theme,
    ),
    {
      kind: "text",
      name: "Showcase Headline",
      x: 0.72,
      y: 1.16,
      w: 4.55,
      h: 1.42,
      runs: normalizeRuns(slide.title, theme.text.onLightAccent),
      fontRole: "display",
      sizePt: 27,
      bold: true,
      color: theme.text.onLightPrimary,
      lineHeight: 1.15,
      valign: "top",
      animate: { preset: "fade-glide", delayMs: 80, durMs: 460 },
    },
    {
      kind: "text",
      name: "Showcase Subtitle",
      x: 0.72,
      y: 2.68,
      w: 4.48,
      h: 0.88,
      runs: normalizeRuns(slide.subtitle, theme.text.onLightAccent, false),
      fontRole: "body",
      sizePt: 13,
      color: theme.text.onLightSecondary,
      lineHeight: 1.4,
      valign: "top",
      animate: { preset: "fade-glide", delayMs: 160, durMs: 460 },
    },
  ];

  // Left narrative bullet rows (grouped)
  (slide.bullets ?? []).forEach((b, i) => {
    const by = 3.78 + i * 0.96;
    prims.push({
      kind: "group",
      name: `Showcase Point ${i + 1}`,
      x: 0.72,
      y: by,
      w: 4.45,
      h: 0.82,
      animate: { preset: "fade-glide", delayMs: 240 + i * 95, durMs: 420 },
      children: [
        {
          kind: "shape",
          name: `Showcase Point Card ${i + 1}`,
          geom: "roundRect",
          cornerRadius: Math.min(14000, (theme.layout?.cardRadius ?? 7500) + 3500),
          x: 0.72,
          y: by,
          w: 4.45,
          h: 0.82,
          fill: theme.surfaces.lightCard,
          border: { ...theme.surfaces.lightCardBorder, widthPt: 0.65 },
          shadow: theme.shadows.cardLight,
        },
        {
          kind: "shape",
          name: `Showcase Dot ${i + 1}`,
          geom: "ellipse",
          x: 0.94,
          y: by + 0.31,
          w: 0.16,
          h: 0.16,
          fill: i === 0 ? theme.palette.accent1 : i === 1 ? theme.palette.accent2 : theme.palette.accent3,
          border: "none",
        },
        {
          kind: "text",
          name: `Showcase Point Text ${i + 1}`,
          x: 1.24,
          y: by + 0.1,
          w: 3.78,
          h: 0.64,
          paragraphs: [
            { runs: [{ text: b.label, sizePt: 12.5, bold: true, color: theme.text.onLightPrimary }], lineHeight: 1.1 },
            { runs: [{ text: b.detail, sizePt: 10.5, color: theme.text.onLightSecondary }], lineHeight: 1.25 },
          ],
          valign: "middle",
        },
      ],
    });
  });

  // Right UI Showcase Screenshot Frame with roundRect mask + 25pt floating shadow!
  const frameX = 5.52;
  const frameY = 1.06;
  const frameW = 7.08;
  const frameH = 4.42;
  const glassLightFrame = (theme.layout?.uiFrameStyle ?? "glass-light") === "glass-light";

  prims.push({
    kind: "shape",
    name: "UI Bezel Backdrop",
    geom: "roundRect",
    cornerRadius: 4800,
    x: frameX - 0.1,
    y: frameY - 0.1,
    w: frameW + 0.2,
    h: frameH + 0.2,
    fill: glassLightFrame ? { hex: "FFFFFF", alpha: 0.96 } : { hex: "0F172A", alpha: 0.94 },
    border: glassLightFrame
      ? { ...theme.surfaces.lightCardBorder, widthPt: 0.85 }
      : { hex: "334155", alpha: 0.7, widthPt: 1.0 },
    shadow: theme.shadows.floatingUi,
    animate: { preset: "fade-glide", delayMs: 180, durMs: 520 },
  });

  prims.push({
    kind: "image",
    name: "UI Live Screenshot",
    x: frameX,
    y: frameY,
    w: frameW,
    h: frameH,
    pngKey: slide.imageKey,
    mask: "roundRect",
    cornerRadius: 3600,
    alt: slide.imageAlt ?? "FDAI Console Live Dashboard",
    animate: { preset: "fade-glide", delayMs: 200, durMs: 520 },
  });

  // Floating pill callouts below screenshot
  const callouts = slide.callouts ?? [];
  callouts.forEach((c, i) => {
    const cx = frameX + i * 3.62;
    const cy = 5.84;
    prims.push({
      kind: "group",
      name: `Showcase Callout ${i + 1}`,
      x: cx,
      y: cy,
      w: 3.44,
      h: 0.84,
      animate: { preset: "fade-glide", delayMs: 360 + i * 100, durMs: 420 },
      children: [
        {
          kind: "shape",
          name: `Callout Bg ${i + 1}`,
          geom: "roundRect",
          cornerRadius: 16000,
          x: cx,
          y: cy,
          w: 3.44,
          h: 0.84,
          fill: glassLightFrame ? theme.surfaces.lightCard : { hex: "0F172A", alpha: 0.92 },
          border: glassLightFrame
            ? { hex: theme.palette.accent1, alpha: 0.28, widthPt: 0.75 }
            : { hex: theme.palette.accent2, alpha: 0.4, widthPt: 0.9 },
          shadow: theme.shadows.cardLight,
        },
        {
          kind: "text",
          name: `Callout Content ${i + 1}`,
          x: cx + 0.22,
          y: cy + 0.1,
          w: 3.0,
          h: 0.64,
          paragraphs: [
            { runs: [{ text: c.label, sizePt: 9.5, bold: true, color: glassLightFrame ? theme.text.onLightAccent : theme.text.onDarkAccent }], lineHeight: 1.05 },
            { runs: [{ text: c.value, sizePt: 12, bold: true, color: glassLightFrame ? theme.text.onLightPrimary : theme.text.onDarkPrimary }], lineHeight: 1.2 },
          ],
          valign: "middle",
        },
      ],
    });
  });

  prims.push(...makeFooter(idx + 1, total, slide.footer, false, theme));
  return {
    id: slide.id,
    archetype: slide.archetype,
    dark: false,
    background: theme.surfaces.lightCanvas,
    transition: slide.transition ?? "fade",
    speakerNotes: slide.speakerNotes ?? "",
    primitives: prims,
  };
}
