/** Keynote slide archetype renderers: single layout source shared by OOXML compiler and HTML Canvas. */
import { SLIDE_HEIGHT_IN, SLIDE_WIDTH_IN } from "../xml-utils.mjs";

function normalizeRuns(value, accentHex, serifAccent = true) {
  if (Array.isArray(value)) {
    return value.map((seg) => {
      if (typeof seg === "string") return { text: seg };
      const out = { text: seg.text ?? "" };
      if (seg.serif && serifAccent) {
        out.fontRole = "serif";
        out.italic = seg.italic ?? false;
      }
      if (seg.accent) {
        out.color = accentHex;
      } else if (seg.color) {
        out.color = seg.color;
      }
      if (seg.bold !== undefined) out.bold = seg.bold;
      if (seg.sizePt !== undefined) out.sizePt = seg.sizePt;
      return out;
    });
  }
  return [{ text: String(value ?? "") }];
}

function makePill(name, x, y, w, h, label, dark, theme, animate) {
  const fill = dark ? theme.surfaces.pillDarkBg : theme.surfaces.pillLightBg;
  const border = dark
    ? { ...theme.surfaces.pillDarkBorder, widthPt: 0.9 }
    : { ...theme.surfaces.pillLightBorder, widthPt: 0.9 };
  const color = dark ? theme.text.onDarkAccent : theme.text.onLightAccent;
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
    animate,
    text: {
      runs: [{ text: label, bold: true, sizePt: 10.5, color, letterSpacingPt: 0.6 }],
      align: "center",
      valign: "middle",
      lineHeight: 1.0,
      paddingIn: { l: 0.1, t: 0.02, r: 0.1, b: 0.02 },
    },
  };
}

function makeFooter(slideNumber, totalSlides, footerText, dark, theme) {
  const color = dark ? theme.text.onDarkMuted : theme.text.onLightMuted;
  const marginX = theme.layout?.marginXIn ?? 0.72;
  const footerY = theme.layout?.footerYIn ?? 7.06;
  const footerStyle = theme.layout?.footerStyle ?? "split-right";
  const captionPt = theme.typography?.captionPt ?? 9.5;
  const label = footerText ?? "FDAI Autonomous Cloud Operations";

  if (footerStyle === "left-number") {
    return [
      {
        kind: "text",
        name: `Slide Counter S${slideNumber}`,
        x: marginX,
        y: footerY,
        w: 0.52,
        h: 0.28,
        runs: [{ text: String(slideNumber).padStart(2, "0"), sizePt: captionPt, bold: true, color }],
        align: "left",
        valign: "middle",
        lineHeight: 1.0,
      },
      {
        kind: "text",
        name: `Footer Left S${slideNumber}`,
        x: marginX + 0.58,
        y: footerY,
        w: 9.2,
        h: 0.28,
        runs: [{ text: label, sizePt: captionPt, color }],
        align: "left",
        valign: "middle",
        lineHeight: 1.0,
      },
    ];
  }

  return [
    {
      kind: "text",
      name: `Footer Left S${slideNumber}`,
      x: marginX,
      y: footerY,
      w: 8.5,
      h: 0.28,
      runs: [{ text: label, sizePt: captionPt, color }],
      align: "left",
      valign: "middle",
      lineHeight: 1.0,
    },
    {
      kind: "text",
      name: `Slide Counter S${slideNumber}`,
      x: SLIDE_WIDTH_IN - marginX - 1.21,
      y: footerY,
      w: 1.21,
      h: 0.28,
      runs: [{
        text: `${String(slideNumber).padStart(2, "0")} / ${String(totalSlides).padStart(2, "0")}`,
        sizePt: captionPt,
        bold: true,
        color,
      }],
      align: "right",
      valign: "middle",
      lineHeight: 1.0,
    },
  ];
}

function plainTextOfRuns(titleSpec) {
  if (typeof titleSpec === "string") return titleSpec.trim();
  if (Array.isArray(titleSpec)) {
    return titleSpec.map((r) => (typeof r === "string" ? r : (r?.text ?? ""))).join("").trim();
  }
  return "";
}

function renderCover(slide, idx, total, theme) {
  const hasSlideBgImg = Boolean(slide.backgroundImage?.dataUrl || slide.backgroundImage?.path);
  const hasThemeBgImg = Boolean(
    theme.surfaces?.coverBackgroundImage?.dataUrl && theme.layout?.useCoverBackgroundImage !== false,
  );
  const hasCoverBgImg = hasSlideBgImg || hasThemeBgImg;
  const coverBgKey = hasSlideBgImg ? `slide-bg-${slide.id}` : hasThemeBgImg ? "cover-bg-image" : null;

  const dark = hasSlideBgImg && typeof slide.backgroundImage?.coverDark === "boolean"
    ? slide.backgroundImage.coverDark
    : (theme.layout?.coverDark ?? true);
  const orb1 = theme.surfaces.orbPrimary ?? theme.palette.accent2;
  const orb2 = theme.surfaces.orbSecondary ?? theme.palette.accent3;
  const fadeHex = dark
    ? (theme.surfaces.darkCanvas?.stops?.[0]?.hex ?? "071124")
    : (theme.surfaces.chapterLightCanvas?.stops?.[0]?.hex ?? "FFFFFF");
  const accentColor = dark ? theme.text.onDarkAccent : theme.text.onLightAccent;
  const primaryColor = dark ? theme.text.onDarkPrimary : theme.text.onLightPrimary;
  const secondaryColor = dark ? theme.text.onDarkSecondary : theme.text.onLightSecondary;
  const mutedColor = dark ? theme.text.onDarkMuted : theme.text.onLightMuted;

  const eyebrowText = String(slide.eyebrow ?? "").trim();
  const brandLogoKey = String(slide.brandLogoKey ?? "").trim();
  const brandLogoAlt = String(slide.brandLogoAlt ?? "Microsoft").trim();
  const brandSubtitleText = String(slide.brandSubtitle ?? "").trim();
  const subtitleText =
    typeof slide.subtitle === "string" ? slide.subtitle.trim() : plainTextOfRuns(slide.subtitle);
  const titlePlain = plainTextOfRuns(slide.title);
  const chips = Array.isArray(slide.chips) ? slide.chips : [];
  const coverNoteText = String(slide.coverNote ?? "").trim();
  const footerText = String(slide.footer ?? "").trim();

  const isBrandWordmark = Boolean(brandSubtitleText) || (titlePlain.length > 0 && titlePlain.length <= 12 && !eyebrowText);
  const zone = hasSlideBgImg && slide.backgroundImage?.coverTextZone
    ? slide.backgroundImage.coverTextZone
    : (theme.layout?.coverTextZone ?? null);
  const leftX = hasCoverBgImg && zone && zone.align !== "right-col"
    ? Math.max(0.68, Math.min(1.05, Number(zone.x) + 0.1))
    : 0.82;
  const contentW = hasCoverBgImg
    ? zone && zone.w
      ? Math.max(4.8, Math.min(5.75, Number(zone.w)))
      : 5.3
    : isBrandWordmark
      ? 6.6
      : 10.6;

  const prims = [];

  if (!hasCoverBgImg) {
    // Subtle atmospheric radial glow only on synthetic canvas (suppressed when template photo background is active)
    prims.push(
      {
        kind: "shape",
        name: "Cover Glow Primary",
        geom: "ellipse",
        x: 7.9,
        y: -1.8,
        w: 6.8,
        h: 6.8,
        fill: {
          type: "radial",
          stops: dark
            ? [
                { pos: 0, hex: orb1, alpha: 0.24 },
                { pos: 42, hex: orb2, alpha: 0.08 },
                { pos: 72, hex: fadeHex, alpha: 0.0 },
                { pos: 100, hex: fadeHex, alpha: 0.0 },
              ]
            : [
                { pos: 0, hex: orb1, alpha: 0.42 },
                { pos: 45, hex: orb2, alpha: 0.16 },
                { pos: 74, hex: fadeHex, alpha: 0.0 },
                { pos: 100, hex: fadeHex, alpha: 0.0 },
              ],
        },
        border: "none",
      },
      {
        kind: "shape",
        name: "Cover Glow Secondary",
        geom: "ellipse",
        x: -1.6,
        y: 4.3,
        w: 6.0,
        h: 5.2,
        fill: {
          type: "radial",
          stops: dark
            ? [
                { pos: 0, hex: orb2, alpha: 0.16 },
                { pos: 44, hex: theme.palette.accent4, alpha: 0.05 },
                { pos: 72, hex: fadeHex, alpha: 0.0 },
                { pos: 100, hex: fadeHex, alpha: 0.0 },
              ]
            : [
                { pos: 0, hex: theme.surfaces.orbTertiary ?? orb2, alpha: 0.32 },
                { pos: 46, hex: orb2, alpha: 0.12 },
                { pos: 74, hex: fadeHex, alpha: 0.0 },
                { pos: 100, hex: fadeHex, alpha: 0.0 },
              ],
        },
        border: "none",
      },
    );
  }

  if (brandLogoKey) {
    // Top-left brand mark aligned to the cover text rail (native 224x48 aspect ratio = 4.667:1)
    prims.push({
      kind: "image",
      name: "Cover Brand Logo",
      pngKey: brandLogoKey,
      alt: brandLogoAlt,
      fit: "contain",
      x: leftX,
      y: 0.56,
      w: 1.54,
      h: 0.33,
      animate: { preset: "fade-glide", delayMs: 40, durMs: 380 },
    });
  }

  if (isBrandWordmark && !eyebrowText && chips.length === 0) {
    // Clean minimalist executive title lockup (modeled on studio keynote templates)
    const baseY = hasCoverBgImg ? 2.18 : 2.32;
    const titleSizePt = titlePlain.length <= 6 ? 64 : 52;

    prims.push({
      kind: "text",
      name: "Cover Headline",
      x: leftX,
      y: baseY,
      w: contentW,
      h: 1.02,
      runs: normalizeRuns(slide.title, accentColor),
      fontRole: "display",
      sizePt: titleSizePt,
      bold: true,
      letterSpacingPt: -1.2,
      color: primaryColor,
      lineHeight: 1.0,
      valign: "top",
      animate: { preset: "fade-glide", delayMs: 80, durMs: 460 },
    });

    let nextY = baseY + 1.02;
    if (brandSubtitleText) {
      prims.push({
        kind: "text",
        name: "Cover Brand Subtitle",
        x: leftX,
        y: nextY,
        w: contentW,
        h: 0.52,
        runs: [{ text: brandSubtitleText }],
        fontRole: "display",
        sizePt: 21,
        bold: true,
        letterSpacingPt: -0.2,
        color: accentColor,
        lineHeight: 1.15,
        valign: "top",
        animate: { preset: "fade-glide", delayMs: 160, durMs: 460 },
      });
      nextY += 0.58;
    } else {
      nextY += 0.14;
    }

    if (subtitleText) {
      prims.push({
        kind: "text",
        name: "Cover Subtitle",
        x: leftX,
        y: nextY + 0.1,
        w: Math.min(contentW, 5.25),
        h: 1.05,
        runs: normalizeRuns(slide.subtitle, accentColor, false),
        fontRole: "body",
        sizePt: 15.5,
        color: secondaryColor,
        lineHeight: 1.55,
        valign: "top",
        animate: { preset: "fade-glide", delayMs: 220, durMs: 480 },
      });
    }
  } else {
    // Editorial cover layout when eyebrow or metadata chips are explicitly requested
    let cursorY = 1.48;
    if (eyebrowText) {
      prims.push(
        makePill(
          "Cover Eyebrow Pill",
          leftX,
          cursorY,
          3.15,
          0.38,
          eyebrowText,
          dark,
          theme,
          { preset: "fade-glide", delayMs: 60, durMs: 400 },
        ),
      );
      cursorY += 0.68;
    }

    prims.push({
      kind: "text",
      name: "Cover Headline",
      x: leftX,
      y: cursorY,
      w: contentW,
      h: 2.2,
      runs: normalizeRuns(slide.title, accentColor),
      fontRole: "display",
      sizePt: 44,
      bold: true,
      color: primaryColor,
      lineHeight: 1.08,
      valign: "top",
      animate: { preset: "fade-glide", delayMs: 120, durMs: 480 },
    });

    if (brandSubtitleText) {
      prims.push({
        kind: "text",
        name: "Cover Brand Subtitle",
        x: leftX,
        y: cursorY + 1.15,
        w: contentW,
        h: 0.48,
        runs: [{ text: brandSubtitleText }],
        fontRole: "display",
        sizePt: 20,
        bold: true,
        color: accentColor,
        lineHeight: 1.2,
        valign: "top",
        animate: { preset: "fade-glide", delayMs: 190, durMs: 460 },
      });
    }

    if (subtitleText) {
      prims.push({
        kind: "text",
        name: "Cover Subtitle",
        x: leftX,
        y: cursorY + (brandSubtitleText ? 1.85 : 2.38),
        w: Math.min(contentW, 7.6),
        h: 1.1,
        runs: normalizeRuns(slide.subtitle, accentColor, false),
        fontRole: "body",
        sizePt: 16.5,
        color: secondaryColor,
        lineHeight: 1.48,
        valign: "top",
        animate: { preset: "fade-glide", delayMs: 240, durMs: 480 },
      });
    }

    // Bottom metadata chips (rendered only when explicitly provided)
    chips.forEach((chip, i) => {
      const cx = leftX + i * 2.6;
      prims.push({
        kind: "shape",
        name: `Cover Chip ${i + 1}`,
        geom: "roundRect",
        cornerRadius: 16000,
        x: cx,
        y: 6.1,
        w: 2.4,
        h: 0.58,
        fill: dark ? { hex: "FFFFFF", alpha: 0.06 } : theme.surfaces.lightCard,
        border: dark
          ? { hex: "94A3B8", alpha: 0.24, widthPt: 0.7 }
          : { ...theme.surfaces.lightCardBorder, widthPt: 0.65 },
        shadow: dark ? undefined : theme.shadows.cardLight,
        animate: { preset: "fade-glide", delayMs: 360 + i * 90, durMs: 420 },
        text: {
          paragraphs: [
            {
              runs: [{ text: chip.label, sizePt: 9, bold: true, color: mutedColor }],
              lineHeight: 1.0,
            },
            {
              runs: [{ text: chip.value, sizePt: 11.5, bold: true, color: primaryColor }],
              lineHeight: 1.15,
            },
          ],
          align: "left",
          valign: "middle",
          paddingIn: { l: 0.16, t: 0.05, r: 0.12, b: 0.05 },
        },
      });
    });
  }

  if (coverNoteText) {
    prims.push({
      kind: "text",
      name: "Cover Reference Note",
      x: leftX,
      y: 6.74,
      w: Math.max(contentW, 6.2),
      h: 0.38,
      runs: [{ text: coverNoteText }],
      fontRole: "body",
      sizePt: 10.5,
      color: mutedColor,
      lineHeight: 1.3,
      valign: "bottom",
      animate: { preset: "fade-glide", delayMs: 280, durMs: 440 },
    });
  }

  if (footerText) {
    prims.push(...makeFooter(idx + 1, total, footerText, dark, theme));
  }

  const fallbackBg = dark
    ? theme.surfaces.darkCanvas
    : (theme.surfaces.chapterLightCanvas ?? theme.surfaces.lightCanvas);

  return {
    id: slide.id,
    archetype: slide.archetype,
    dark,
    background: coverBgKey
      ? { type: "image", mediaKey: coverBgKey, fallbackFill: fallbackBg }
      : fallbackBg,
    transition: slide.transition ?? "fade",
    speakerNotes: slide.speakerNotes ?? "",
    primitives: prims,
  };
}

function renderChapterMorph(slide, idx, total, theme) {
  const dark = theme.layout?.chapterDark ?? true;
  const orb1 = theme.surfaces.orbPrimary ?? theme.palette.accent2;
  const orb2 = theme.surfaces.orbSecondary ?? theme.palette.accent3;
  const fadeHex = dark
    ? (theme.surfaces.darkCanvas?.stops?.[0]?.hex ?? "071124")
    : (theme.surfaces.chapterLightCanvas?.stops?.[0]?.hex ?? "FFFFFF");
  const accentColor = dark ? theme.text.onDarkAccent : theme.text.onLightAccent;
  const primaryColor = dark ? theme.text.onDarkPrimary : theme.text.onLightPrimary;
  const secondaryColor = dark ? theme.text.onDarkSecondary : theme.text.onLightSecondary;

  const prims = [
    // Named with "!!" so PowerPoint Morph smoothly tracks and transforms them onto Slide 3
    {
      kind: "shape",
      name: "!!morph-orb",
      geom: "ellipse",
      x: 7.8,
      y: 0.65,
      w: 5.9,
      h: 5.9,
      fill: {
        type: "radial",
        stops: dark
          ? [
              { pos: 0, hex: orb1, alpha: 0.28 },
              { pos: 40, hex: orb2, alpha: 0.1 },
              { pos: 72, hex: fadeHex, alpha: 0.0 },
              { pos: 100, hex: fadeHex, alpha: 0.0 },
            ]
          : [
              { pos: 0, hex: orb1, alpha: 0.7 },
              { pos: 44, hex: theme.surfaces.orbTertiary ?? orb2, alpha: 0.3 },
              { pos: 74, hex: fadeHex, alpha: 0.0 },
              { pos: 100, hex: fadeHex, alpha: 0.0 },
            ],
      },
      border: "none",
    },
    makePill(
      "!!morph-pill",
      0.85,
      2.1,
      2.85,
      0.4,
      slide.eyebrow ?? "01 ARCHITECTURE",
      dark,
      theme,
    ),
    {
      kind: "shape",
      name: "!!morph-rule",
      geom: "roundRect",
      cornerRadius: 50000,
      x: 0.85,
      y: 2.72,
      w: 1.6,
      h: 0.07,
      fill: {
        type: "linear",
        angle: 0,
        stops: [
          { pos: 0, hex: theme.palette.accent1 },
          { pos: 100, hex: theme.palette.accent3 },
        ],
      },
      border: "none",
    },
    {
      kind: "text",
      name: "Chapter Statement",
      x: 0.85,
      y: 3.04,
      w: 10.6,
      h: 2.25,
      runs: normalizeRuns(slide.title, accentColor),
      fontRole: "display",
      sizePt: 42,
      bold: true,
      color: primaryColor,
      lineHeight: 1.08,
      valign: "top",
      animate: { preset: "fade-glide", delayMs: 120, durMs: 480 },
    },
    {
      kind: "text",
      name: "Chapter Caption",
      x: 0.85,
      y: 5.42,
      w: 8.6,
      h: 0.9,
      runs: normalizeRuns(slide.subtitle, accentColor, false),
      fontRole: "body",
      sizePt: 16,
      color: secondaryColor,
      lineHeight: 1.4,
      valign: "top",
      animate: { preset: "fade-glide", delayMs: 220, durMs: 460 },
    },
    ...makeFooter(idx + 1, total, slide.footer, dark, theme),
  ];

  return {
    id: slide.id,
    archetype: slide.archetype,
    dark,
    background: dark ? theme.surfaces.darkCanvas : (theme.surfaces.chapterLightCanvas ?? theme.surfaces.lightCanvas),
    transition: slide.transition ?? "fade",
    speakerNotes: slide.speakerNotes ?? "",
    primitives: prims,
  };
}

function renderBentoKpi(slide, idx, total, theme) {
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

function renderUiShowcase(slide, idx, total, theme) {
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

function renderArchitectureSvg(slide, idx, total, theme) {
  const dark = theme.layout?.archDark ?? true;
  const accentColor = dark ? theme.text.onDarkAccent : theme.text.onLightAccent;
  const primaryColor = dark ? theme.text.onDarkPrimary : theme.text.onLightPrimary;

  const prims = [
    makePill(
      "Arch Pill",
      0.72,
      0.54,
      2.85,
      0.34,
      slide.eyebrow ?? "03 CONTROL LOOP",
      dark,
      theme,
    ),
    {
      kind: "text",
      name: "Arch Headline",
      x: 0.72,
      y: 1.02,
      w: 11.8,
      h: 0.82,
      runs: normalizeRuns(slide.title, accentColor),
      fontRole: "display",
      sizePt: 29,
      bold: true,
      color: primaryColor,
      lineHeight: 1.08,
      valign: "top",
    },
    // Dark theater stage card housing crisp vector SVG diagram (floating on light canvas or integrated on dark canvas)
    {
      kind: "shape",
      name: "Arch Stage Card",
      geom: "roundRect",
      cornerRadius: 4800,
      x: 0.72,
      y: 1.96,
      w: 11.89,
      h: 3.68,
      fill: dark ? theme.surfaces.darkCard : theme.surfaces.darkCanvas,
      border: dark
        ? { ...theme.surfaces.darkCardBorder, widthPt: 0.9 }
        : { hex: theme.palette.accent1, alpha: 0.22, widthPt: 0.8 },
      shadow: dark ? theme.shadows.cardDark : theme.shadows.floatingUi,
      animate: { preset: "fade-glide", delayMs: 100, durMs: 480 },
    },
    {
      kind: "svg",
      name: "Arch Vector Diagram",
      x: 0.92,
      y: 2.1,
      w: 11.49,
      h: 3.4,
      svgKey: slide.diagramSvgKey,
      pngKey: slide.diagramPngKey,
      alt: slide.diagramAlt ?? "FDAI Control Loop Vector Architecture",
      animate: { preset: "fade-glide", delayMs: 160, durMs: 500 },
    },
  ];

  // Bottom 3-column summary strips (grouped)
  const strips = slide.strips ?? [];
  const gap = 0.24;
  const startX = 0.72;
  const stripW = (SLIDE_WIDTH_IN - startX * 2 - gap * (strips.length - 1)) / Math.max(1, strips.length);
  strips.forEach((s, i) => {
    const sx = startX + i * (stripW + gap);
    const sy = 5.84;
    const sh = 1.0;
    prims.push({
      kind: "group",
      name: `Arch Strip ${i + 1}`,
      x: sx,
      y: sy,
      w: stripW,
      h: sh,
      animate: { preset: "fade-glide", delayMs: 260 + i * 95, durMs: 420 },
      children: [
        {
          kind: "shape",
          name: `Arch Strip Bg ${i + 1}`,
          geom: "roundRect",
          cornerRadius: Math.min(12000, (theme.layout?.cardRadius ?? 7500) + 2500),
          x: sx,
          y: sy,
          w: stripW,
          h: sh,
          fill: dark ? { hex: "FFFFFF", alpha: 0.06 } : theme.surfaces.lightCard,
          border: dark
            ? { hex: theme.palette.accent3, alpha: 0.22, widthPt: 0.75 }
            : { ...theme.surfaces.lightCardBorder, widthPt: 0.65 },
          shadow: dark ? undefined : theme.shadows.cardLight,
        },
        {
          kind: "text",
          name: `Arch Strip Copy ${i + 1}`,
          x: sx + 0.2,
          y: sy + 0.1,
          w: stripW - 0.4,
          h: sh - 0.2,
          paragraphs: [
            { runs: [{ text: s.title, sizePt: 12, bold: true, color: dark ? theme.text.onDarkAccent : theme.text.onLightAccent }], lineHeight: 1.1 },
            { runs: [{ text: s.detail, sizePt: 11, color: dark ? theme.text.onDarkSecondary : theme.text.onLightSecondary }], lineHeight: 1.3 },
          ],
          valign: "middle",
        },
      ],
    });
  });

  prims.push(...makeFooter(idx + 1, total, slide.footer, dark, theme));
  return {
    id: slide.id,
    archetype: slide.archetype,
    dark,
    background: dark ? theme.surfaces.darkCanvas : theme.surfaces.lightCanvas,
    transition: slide.transition ?? "fade",
    speakerNotes: slide.speakerNotes ?? "",
    primitives: prims,
  };
}

function renderIconMatrix(slide, idx, total, theme) {
  const prims = [
    makePill(
      "Matrix Pill",
      0.72,
      0.62,
      2.8,
      0.34,
      slide.eyebrow ?? "04 AZURE ECOSYSTEM",
      false,
      theme,
    ),
    {
      kind: "text",
      name: "Matrix Headline",
      x: 0.72,
      y: 1.12,
      w: 4.42,
      h: 1.68,
      runs: normalizeRuns(slide.title, theme.text.onLightAccent),
      fontRole: "display",
      sizePt: 24.5,
      bold: true,
      color: theme.text.onLightPrimary,
      lineHeight: 1.14,
      valign: "top",
    },
    {
      kind: "text",
      name: "Matrix Subtitle",
      x: 0.72,
      y: 3.02,
      w: 4.3,
      h: 1.0,
      runs: normalizeRuns(slide.subtitle, theme.text.onLightAccent, false),
      fontRole: "body",
      sizePt: 13.5,
      color: theme.text.onLightSecondary,
      lineHeight: 1.42,
      valign: "top",
    },
    // Executive closing callout card on lower-left
    {
      kind: "group",
      name: "Closing Action Card",
      x: 0.72,
      y: 4.18,
      w: 4.3,
      h: 2.52,
      animate: { preset: "fade-glide", delayMs: 220, durMs: 460 },
      children: [
        {
          kind: "shape",
          name: "Closing Card Bg",
          geom: "roundRect",
          cornerRadius: theme.layout?.cardRadius ?? 7500,
          x: 0.72,
          y: 4.18,
          w: 4.3,
          h: 2.52,
          fill: theme.surfaces.darkCanvas,
          border: { hex: theme.palette.accent1, alpha: 0.3, widthPt: 0.85 },
          shadow: theme.shadows.cardLight,
        },
        {
          kind: "text",
          name: "Closing Card Copy",
          x: 0.98,
          y: 4.4,
          w: 3.78,
          h: 2.1,
          paragraphs: [
            { runs: [{ text: slide.closingKicker ?? "NEXT STEP", sizePt: 10, bold: true, color: theme.text.onDarkAccent, letterSpacingPt: 0.6 }], lineHeight: 1.1, spaceAfterPt: 6 },
            { runs: [{ text: slide.closingTitle ?? "", sizePt: 14.5, bold: true, color: theme.text.onDarkPrimary }], lineHeight: 1.22, spaceAfterPt: 8 },
            ...(slide.bullets ?? []).map((b) => ({
              runs: [{ text: `- ${b.label}`, sizePt: 11.2, color: theme.text.onDarkSecondary }],
              lineHeight: 1.35,
              spaceAfterPt: 3,
            })),
          ],
          valign: "top",
        },
      ],
    },
  ];

  // Right 4x3 Azure Ecosystem Official SVG Icon Matrix (12 grouped tiles)
  const tiles = slide.tiles ?? [];
  const cols = 4;
  const startX = 5.38;
  const startY = 1.02;
  const gapX = 0.2;
  const gapY = 0.22;
  const tileW = (SLIDE_WIDTH_IN - 0.72 - startX - gapX * (cols - 1)) / cols;
  const tileH = 1.74;

  tiles.slice(0, 12).forEach((tile, i) => {
    const col = i % cols;
    const row = Math.floor(i / cols);
    const tx = startX + col * (tileW + gapX);
    const ty = startY + row * (tileH + gapY);

    prims.push({
      kind: "group",
      name: `Azure Tile ${i + 1}`,
      x: tx,
      y: ty,
      w: tileW,
      h: tileH,
      animate: { preset: "fade-glide", delayMs: 100 + row * 90 + col * 35, durMs: 400 },
      children: [
        {
          kind: "shape",
          name: `Tile Bg ${i + 1}`,
          geom: "roundRect",
          cornerRadius: Math.min(12000, (theme.layout?.cardRadius ?? 7500) + 1500),
          x: tx,
          y: ty,
          w: tileW,
          h: tileH,
          fill: theme.surfaces.lightCard,
          border: { ...theme.surfaces.lightCardBorder, widthPt: 0.65 },
          shadow: theme.shadows.cardLight,
        },
        {
          kind: "svg",
          name: `Tile Icon ${i + 1}`,
          x: tx + (tileW - 0.56) / 2,
          y: ty + 0.22,
          w: 0.56,
          h: 0.56,
          svgKey: tile.svgKey,
          pngKey: tile.pngKey,
          alt: tile.name,
        },
        {
          kind: "text",
          name: `Tile Label ${i + 1}`,
          x: tx + 0.08,
          y: ty + 0.88,
          w: tileW - 0.16,
          h: 0.74,
          paragraphs: [
            { runs: [{ text: tile.name, sizePt: 10.5, bold: true, color: theme.text.onLightPrimary }], align: "center", lineHeight: 1.15 },
            { runs: [{ text: tile.role, sizePt: 9, color: theme.text.onLightMuted }], align: "center", lineHeight: 1.15 },
          ],
          align: "center",
          valign: "top",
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

/**
 * Archetype 7: Dark Statement (Microsoft IQ dark-contrast thesis card with mint-to-sky gradient headline,
 * 4 separated domain pillars, and a bottom-straddling gradient pill badge).
 */
function renderDarkStatement(slide, idx, total, theme) {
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

  // Top gradient headline
  prims.push({
    kind: "text",
    name: "Statement Headline",
    x: 0.60,
    y: 0.88,
    w: SLIDE_WIDTH_IN - 1.20,
    h: 0.88,
    text: typeof slide.title === "string" ? slide.title : plainTextOfRuns(slide.title),
    sizePt: 27.5,
    bold: true,
    fontRole: "display",
    color: "9EF0B5",
    textFill: accentGradient,
    align: "center",
    valign: "middle",
    lineHeight: 1.18,
  });

  // Central dark slate rounded card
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

  // Card gradient subheading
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

  // Card body copy (2 clean centered lines)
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

  // 4 operational pillars separated by thin vertical hairlines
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

  // Bottom gradient pill badge straddling the lower edge of the dark card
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

const ARCHETYPE_MAP = {
  cover: renderCover,
  "dark-statement": renderDarkStatement,
  "chapter-morph": renderChapterMorph,
  "bento-kpi": renderBentoKpi,
  "ui-showcase": renderUiShowcase,
  "architecture-svg": renderArchitectureSvg,
  "icon-matrix": renderIconMatrix,
};

function mapLightColorToDark(hex, theme) {
  if (!hex || typeof hex !== "string") return hex;
  const norm = hex.replace(/^#/, "").toUpperCase();
  const t = theme.text ?? {};
  if (norm === (t.onLightPrimary ?? "").toUpperCase()) return t.onDarkPrimary;
  if (norm === (t.onLightSecondary ?? "").toUpperCase()) return t.onDarkSecondary;
  if (norm === (t.onLightMuted ?? "").toUpperCase()) return t.onDarkMuted;
  if (norm === (t.onLightAccent ?? "").toUpperCase()) return t.onDarkAccent;
  return hex;
}

function transformRunsForBlueprint(runs, { convertDark, disableSerif, titleScale, bodyScale }, theme) {
  if (!Array.isArray(runs)) return runs;
  return runs.map((r) => {
    if (typeof r === "string") return r;
    const next = { ...r };
    if (convertDark && next.color) {
      next.color = mapLightColorToDark(next.color, theme);
    }
    if (disableSerif && next.fontRole === "serif") {
      next.fontRole = "display";
      next.italic = false;
      next.bold = true;
    }
    if (typeof next.sizePt === "number") {
      const scale = next.sizePt >= 22 ? titleScale : bodyScale;
      if (scale !== 1) {
        next.sizePt = Number((next.sizePt * scale).toFixed(1));
      }
    }
    return next;
  });
}

function applyBlueprintToScene(scene, theme) {
  if (scene.preserveOwnSurface) {
    return scene;
  }
  const layout = theme.layout ?? {};
  const typo = theme.typography ?? null;

  const baseMarginX = 0.72;
  const targetMarginX = typeof layout.marginXIn === "number" ? layout.marginXIn : baseMarginX;
  const baseContentW = SLIDE_WIDTH_IN - baseMarginX * 2;
  const targetContentW = SLIDE_WIDTH_IN - targetMarginX * 2;
  const scaleX = targetContentW / baseContentW;
  const needMarginScale = Math.abs(targetMarginX - baseMarginX) >= 0.02;

  const isCoverOrChapter = scene.archetype === "cover" || scene.archetype === "chapter-morph";
  const hasImageBg = scene.background?.type === "image";
  const convertDark = !isCoverOrChapter && Boolean(layout.contentDark) && !scene.dark;
  const disableSerif = typo ? typo.serifPairing === false : false;
  const titleScale = typo?.slideTitlePt ? Math.max(0.9, Math.min(1.06, typo.slideTitlePt / 28)) : 1;
  const bodyScale = typo?.bodyPt ? Math.max(0.92, Math.min(1.06, typo.bodyPt / 12.2)) : 1;
  const customBorderPt = typeof layout.cardBorderWidthPt === "number" ? layout.cardBorderWidthPt : null;
  const disableCardShadow = layout.cardShadowEnabled === false;

  const mapX = (x) => Number((targetMarginX + (x - baseMarginX) * scaleX).toFixed(3));
  const mapW = (w) => Number((w * scaleX).toFixed(3));

  const transformPrim = (prim) => {
    const name = prim.name ?? "";
    const isFooter = name.startsWith("Footer Left") || name.startsWith("Slide Counter");
    const isAmbient = /Glow|morph-orb/i.test(name);
    const next = { ...prim };

    if (needMarginScale && !hasImageBg && !isFooter && !isAmbient && typeof next.x === "number" && typeof next.w === "number") {
      next.x = mapX(next.x);
      next.w = mapW(next.w);
    }

    if (next.kind === "group" && Array.isArray(next.children)) {
      next.children = next.children.map(transformPrim);
      return next;
    }

    if (next.kind === "shape") {
      if (customBorderPt !== null && next.border && typeof next.border === "object" && !isAmbient) {
        if ((next.border.widthPt ?? 0) >= 0.45 && (next.border.widthPt ?? 0) <= 1.0) {
          next.border = { ...next.border, widthPt: customBorderPt };
        }
      }
      if (disableCardShadow && next.shadow && !/Showcase|Frame/i.test(name)) {
        next.shadow = null;
      }
      if (convertDark && !isAmbient) {
        if (next.fill === theme.surfaces?.lightCard || next.fill?.hex === theme.surfaces?.lightCard?.hex) {
          next.fill = theme.surfaces.darkCard;
        } else if (next.fill === theme.surfaces?.pillLightBg || next.fill?.hex === theme.surfaces?.pillLightBg?.hex) {
          next.fill = theme.surfaces.pillDarkBg;
        }
        if (next.border && typeof next.border === "object") {
          if (next.border.hex === theme.surfaces?.lightCardBorder?.hex) {
            next.border = { ...theme.surfaces.darkCardBorder, widthPt: next.border.widthPt };
          } else if (next.border.hex === theme.surfaces?.pillLightBorder?.hex) {
            next.border = { ...theme.surfaces.pillDarkBorder, widthPt: next.border.widthPt };
          }
        }
      }
      if (next.text) {
        const nextText = { ...next.text };
        if (convertDark && nextText.color) nextText.color = mapLightColorToDark(nextText.color, theme);
        if (nextText.runs) {
          nextText.runs = transformRunsForBlueprint(
            nextText.runs,
            { convertDark, disableSerif, titleScale, bodyScale },
            theme,
          );
        }
        if (Array.isArray(nextText.paragraphs)) {
          nextText.paragraphs = nextText.paragraphs.map((p) => ({
            ...p,
            runs: transformRunsForBlueprint(p.runs, { convertDark, disableSerif, titleScale, bodyScale }, theme),
          }));
        }
        next.text = nextText;
      }
    }

    if (next.kind === "text") {
      if (convertDark && next.color) {
        next.color = mapLightColorToDark(next.color, theme);
      }
      if (typeof next.sizePt === "number" && !isFooter) {
        const scale = next.sizePt >= 22 ? titleScale : bodyScale;
        if (scale !== 1) next.sizePt = Number((next.sizePt * scale).toFixed(1));
      }
      if (next.runs) {
        next.runs = transformRunsForBlueprint(
          next.runs,
          { convertDark, disableSerif, titleScale, bodyScale },
          theme,
        );
      }
      if (Array.isArray(next.paragraphs)) {
        next.paragraphs = next.paragraphs.map((p) => ({
          ...p,
          runs: transformRunsForBlueprint(p.runs, { convertDark, disableSerif, titleScale, bodyScale }, theme),
        }));
      }
    }

    return next;
  };

  return {
    ...scene,
    dark: convertDark ? true : scene.dark,
    background: convertDark ? theme.surfaces.darkCanvas : scene.background,
    primitives: (scene.primitives ?? []).map(transformPrim),
  };
}

/**
 * Render all Slide IR entries into normalized layout scenes shared by OOXML and HTML Canvas.
 */
export function buildScenesFromIr(ir, theme) {
  const slides = ir.slides ?? [];
  return slides.map((slide, idx) => {
    const renderer = ARCHETYPE_MAP[slide.archetype];
    if (!renderer) {
      throw new Error(`Unsupported slide archetype '${slide.archetype}' on slide ${idx + 1}`);
    }
    const rawScene = renderer(slide, idx, slides.length, theme);
    return applyBlueprintToScene(rawScene, theme);
  });
}

export { SLIDE_HEIGHT_IN, SLIDE_WIDTH_IN };
