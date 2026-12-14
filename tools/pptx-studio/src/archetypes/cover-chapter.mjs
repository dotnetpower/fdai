/** Cover and chapter-morph slide archetype renderers. */
import { makeFooter, makePill, normalizeRuns, plainTextOfRuns } from "./shared.mjs";

export function renderCover(slide, idx, total, theme) {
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
    const titleSizePt = titlePlain.length <= 6 ? 64 : titlePlain.length <= 14 ? 46 : 38;
    const estLines = titlePlain.includes("\n")
      ? titlePlain.split("\n").length
      : Math.max(1, Math.ceil(titlePlain.length / (titleSizePt >= 46 ? 13 : 16)));
    const titleH = estLines <= 1 ? 1.02 : Math.min(2.1, Number((estLines * (titleSizePt / 72) * 1.2 + 0.18).toFixed(2)));

    prims.push({
      kind: "text",
      name: "Cover Headline",
      x: leftX,
      y: baseY,
      w: contentW,
      h: titleH,
      runs: normalizeRuns(slide.title, accentColor),
      fontRole: "display",
      sizePt: titleSizePt,
      bold: true,
      letterSpacingPt: -1.2,
      color: primaryColor,
      lineHeight: 1.08,
      valign: "top",
      animate: { preset: "fade-glide", delayMs: 80, durMs: 460 },
    });

    let nextY = baseY + titleH + (estLines > 1 ? 0.12 : 0);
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

export function renderChapterMorph(slide, idx, total, theme) {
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
