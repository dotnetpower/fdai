/** Architecture SVG and icon matrix slide archetype renderers. */
import { SLIDE_WIDTH_IN, makeFooter, makePill, normalizeRuns } from "./shared.mjs";

export function renderArchitectureDiagram(slide, idx, total, theme) {
  const dark = theme.layout?.archDark ?? true;
  const lightStage = !dark && slide.stageTone === "light";
  const accentColor = dark ? theme.text.onDarkAccent : theme.text.onLightAccent;
  const primaryColor = dark ? theme.text.onDarkPrimary : theme.text.onLightPrimary;
  const strips = slide.strips ?? [];
  const expanded = strips.length === 0;
  const stageY = expanded ? 1.94 : 1.96;
  const stageH = expanded ? 4.84 : 3.68;
  const svgY = expanded ? 2.08 : 2.1;
  const svgH = expanded ? 4.56 : 3.4;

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
    // Stage card housing crisp vector SVG diagram (light editorial card or dark theater stage)
    {
      kind: "shape",
      name: "Arch Stage Card",
      geom: "roundRect",
      cornerRadius: 4800,
      x: 0.72,
      y: stageY,
      w: 11.89,
      h: stageH,
      fill: lightStage
        ? "FFFFFF"
        : dark
          ? theme.surfaces.darkCard
          : theme.surfaces.darkCanvas,
      border: lightStage
        ? { hex: "CBD5E1", alpha: 0.85, widthPt: 0.9 }
        : dark
          ? { ...theme.surfaces.darkCardBorder, widthPt: 0.9 }
          : { hex: theme.palette.accent1, alpha: 0.22, widthPt: 0.8 },
      shadow: lightStage
        ? { hex: "0F172A", alpha: 0.08, blurPt: 18, distPt: 5, angleDeg: 90 }
        : dark
          ? theme.shadows.cardDark
          : theme.shadows.floatingUi,
      animate: { preset: "fade-glide", delayMs: 100, durMs: 480 },
    },
    {
      kind: "svg",
      name: "Arch Vector Diagram",
      x: 0.92,
      y: svgY,
      w: 11.49,
      h: svgH,
      svgKey: slide.diagramSvgKey,
      pngKey: slide.diagramPngKey,
      alt: slide.diagramAlt ?? "FDAI Control Loop Vector Architecture",
      animate: { preset: "fade-glide", delayMs: 160, durMs: 500 },
    },
  ];

  // Bottom summary strips (optional; omitted when expanded full-stage layout is used)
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

export function renderIconMatrix(slide, idx, total, theme) {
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
