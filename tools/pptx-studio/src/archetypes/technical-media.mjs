/** Technical, media & freeform slide archetypes (Items 18-22): code walkthrough, device mockups, full-bleed photo overlay, FAQ grid, freeform blank. */
import { SLIDE_HEIGHT_IN, SLIDE_WIDTH_IN, makeFooter, makePill, normalizeRuns } from "./shared.mjs";

function baseColors(slide, theme) {
  const dark = slide.dark === true;
  return {
    dark,
    bg: dark ? (theme.surfaces?.darkCanvas ?? "0F172A") : (theme.surfaces?.lightCanvas ?? "FFFFFF"),
    primary: dark ? theme.text.onDarkPrimary : theme.text.onLightPrimary,
    secondary: dark ? theme.text.onDarkSecondary : theme.text.onLightSecondary,
    muted: dark ? theme.text.onDarkMuted : theme.text.onLightMuted,
    accent: dark ? theme.text.onDarkAccent : theme.text.onLightAccent,
    cardBg: dark ? (theme.surfaces?.darkCard ?? "152136") : (theme.surfaces?.lightCard ?? "FFFFFF"),
    cardBorder: { color: dark ? "334155" : "E2E8F0", widthPt: 0.9 },
    marginX: theme.layout?.marginXIn ?? 0.72,
  };
}

function headerPrims(slide, idx, c, theme) {
  const out = [];
  if (slide.eyebrow) out.push(makePill(`Eyebrow S${idx + 1}`, c.marginX, 0.56, 2.5, 0.3, slide.eyebrow, c.dark, theme));
  out.push({
    kind: "text",
    name: `Headline S${idx + 1}`,
    irField: "title",
    x: c.marginX,
    y: slide.eyebrow ? 0.94 : 0.56,
    w: SLIDE_WIDTH_IN - c.marginX * 2,
    h: 0.62,
    runs: normalizeRuns(slide.title ?? "Slide Title", c.accent, true),
    fontRole: "display",
    sizePt: 26,
    bold: true,
    color: c.primary,
  });
  return out;
}

/** 18. code-walkthrough */
export function renderCodeWalkthrough(slide, idx, total, theme) {
  const c = baseColors(slide, theme);
  const prims = [...headerPrims(slide, idx, c, theme)];
  const contentW = SLIDE_WIDTH_IN - c.marginX * 2;
  const codeW = contentW * 0.58;
  const rawCode = String(slide.code ?? "apiVersion: fdai.io/v1\nkind: PolicyGuard\nmetadata:\n  name: production-safety\nspec:\n  dryRun: true");
  const hlLines = new Set(Array.isArray(slide.highlightLines) ? slide.highlightLines.map(Number) : []);
  const codeLines = rawCode.split("\n").slice(0, 18);

  prims.push({
    kind: "shape",
    name: "Code Panel Bg",
    geom: "roundRect",
    cornerRadius: 10000,
    x: c.marginX,
    y: 1.92,
    w: codeW,
    h: 4.82,
    fill: "0B1220",
    border: { color: "334155", widthPt: 1.0 },
  });
  prims.push({
    kind: "text",
    name: "Code Content",
    x: c.marginX + 0.18,
    y: 2.08,
    w: codeW - 0.36,
    h: 4.5,
    paragraphs: codeLines.map((line, li) => {
      const lineNo = li + 1;
      const isHl = hlLines.has(lineNo);
      return {
        runs: [
          { text: `${String(lineNo).padStart(2, " ")}  `, fontFace: "JetBrains Mono", sizePt: 10.5, color: "64748B" },
          { text: line || " ", fontFace: "JetBrains Mono", sizePt: 10.5, color: isHl ? "38BDF8" : "E2E8F0", bold: isHl, highlight: isHl ? "1E3A8A" : undefined },
        ],
        spaceAfterPt: 2,
      };
    }),
    lineHeight: 1.3,
  });

  const callouts = Array.isArray(slide.callouts) && slide.callouts.length > 0
    ? slide.callouts.slice(0, 4)
    : [{ title: "Deterministic Policy", body: "Evaluated before any state mutation." }, { title: "Dry-Run Guard", body: "Verifies target impact prior to execution." }];
  const rightX = c.marginX + codeW + 0.28;
  const rightW = contentW - codeW - 0.28;
  const cardH = Math.min(1.45, (4.82 - 0.18 * (callouts.length - 1)) / callouts.length);

  callouts.forEach((co, ci) => {
    const y = 1.92 + ci * (cardH + 0.18);
    prims.push({
      kind: "shape",
      name: `Code Callout ${ci + 1}`,
      geom: "roundRect",
      cornerRadius: 8000,
      x: rightX,
      y,
      w: rightW,
      h: cardH,
      fill: c.cardBg,
      border: c.cardBorder,
    });
    prims.push({
      kind: "text",
      name: `Card Title ${ci + 1}`,
      x: rightX + 0.18,
      y: y + 0.14,
      w: rightW - 0.36,
      h: 0.32,
      runs: [{ text: String(co.title ?? `Note ${ci + 1}`), bold: true, sizePt: 13.5, color: c.primary }],
    });
    prims.push({
      kind: "text",
      name: `Card Body ${ci + 1}`,
      x: rightX + 0.18,
      y: y + 0.48,
      w: rightW - 0.36,
      h: cardH - 0.6,
      runs: [{ text: String(co.body ?? ""), sizePt: 11.5, color: c.secondary }],
      lineHeight: 1.28,
    });
  });

  prims.push(...makeFooter(idx + 1, total, slide.footer, c.dark, theme));
  return { background: c.bg, primitives: prims, transition: slide.transition ?? "fade", speakerNotes: slide.speakerNotes ?? "", notesMeta: slide.notesMeta ?? null, hidden: slide.hidden === true };
}

/** 19. device-mockup-gallery */
export function renderDeviceMockupGallery(slide, idx, total, theme) {
  const c = baseColors(slide, theme);
  const prims = [...headerPrims(slide, idx, c, theme)];
  const devices = Array.isArray(slide.devices) && slide.devices.length > 0
    ? slide.devices.slice(0, 3)
    : [{ type: "laptop", label: "Desktop Console", imageKey: slide.laptopImageKey }, { type: "tablet", label: "Tablet View", imageKey: slide.tabletImageKey }, { type: "mobile", label: "Mobile Alert", imageKey: slide.mobileImageKey }];

  const slots = [
    { x: c.marginX, y: 2.05, w: 6.4, h: 4.15 },
    { x: c.marginX + 6.7, y: 2.25, w: 3.1, h: 3.95 },
    { x: c.marginX + 10.05, y: 2.55, w: 1.85, h: 3.65 },
  ];

  devices.forEach((dev, di) => {
    const slot = slots[di] ?? slots[0];
    prims.push({
      kind: "shape",
      name: `Device Frame ${di + 1}`,
      geom: "roundRect",
      cornerRadius: 12000,
      x: slot.x,
      y: slot.y,
      w: slot.w,
      h: slot.h,
      fill: "0F172A",
      border: { color: "475569", widthPt: 1.4 },
    });
    if (dev.imageKey) {
      prims.push({
        kind: "image",
        name: `Device Screen ${di + 1}`,
        pngKey: dev.imageKey,
        x: slot.x + 0.14,
        y: slot.y + 0.24,
        w: slot.w - 0.28,
        h: slot.h - 0.48,
        mask: "roundRect",
        cornerRadius: 5000,
        fit: "cover",
        alt: dev.label ?? `Device ${di + 1}`,
      });
    } else {
      prims.push({
        kind: "shape",
        name: `Device Placeholder ${di + 1}`,
        geom: "roundRect",
        cornerRadius: 6000,
        x: slot.x + 0.14,
        y: slot.y + 0.24,
        w: slot.w - 0.28,
        h: slot.h - 0.48,
        fill: c.dark ? "1E293B" : "F1F5F9",
        border: "none",
        text: { runs: [{ text: String(dev.label ?? dev.type ?? "Preview"), bold: true, sizePt: 12, color: c.muted }], align: "center", valign: "middle" },
      });
    }
    prims.push({
      kind: "text",
      name: `Device Label ${di + 1}`,
      x: slot.x,
      y: slot.y + slot.h + 0.1,
      w: slot.w,
      h: 0.32,
      runs: [{ text: String(dev.label ?? dev.type ?? ""), bold: true, sizePt: 11.5, color: c.secondary }],
      align: "center",
    });
  });

  prims.push(...makeFooter(idx + 1, total, slide.footer, c.dark, theme));
  return { background: c.bg, primitives: prims, transition: slide.transition ?? "fade", speakerNotes: slide.speakerNotes ?? "", notesMeta: slide.notesMeta ?? null, hidden: slide.hidden === true };
}

/** 20. full-bleed-photo-overlay */
export function renderFullBleedPhotoOverlay(slide, idx, total, theme) {
  const c = baseColors({ ...slide, dark: true }, theme);
  const prims = [];
  const bgSpec = slide.imageKey
    ? { type: "image", mediaKey: slide.imageKey, fallbackFill: theme.surfaces?.darkCanvas ?? "0F172A" }
    : (theme.surfaces?.darkCanvas ?? "0F172A");

  // Readability scrim
  prims.push({
    kind: "shape",
    name: "Photo Scrim",
    geom: "rect",
    x: 0,
    y: 0,
    w: SLIDE_WIDTH_IN,
    h: SLIDE_HEIGHT_IN,
    fill: { color: "020617", alpha: slide.scrimAlpha ?? 0.56 },
    border: "none",
  });
  // Floating glass card
  prims.push({
    kind: "shape",
    name: "Floating Editorial Card",
    geom: "roundRect",
    cornerRadius: 14000,
    x: c.marginX,
    y: 2.1,
    w: 7.4,
    h: 3.7,
    fill: { color: "0F172A", alpha: 0.82 },
    border: { color: "475569", widthPt: 1.0 },
  });
  if (slide.eyebrow) prims.push(makePill(`Eyebrow S${idx + 1}`, c.marginX + 0.36, 2.42, 2.4, 0.3, slide.eyebrow, true, theme));
  prims.push({
    kind: "text",
    name: `Headline S${idx + 1}`,
    irField: "title",
    x: c.marginX + 0.36,
    y: 2.86,
    w: 6.68,
    h: 1.25,
    runs: normalizeRuns(slide.title ?? "Full-Bleed Editorial Feature", c.accent, true),
    fontRole: "display",
    sizePt: 30,
    bold: true,
    color: "FFFFFF",
    lineHeight: 1.15,
  });
  if (slide.subtitle || slide.body) {
    prims.push({
      kind: "text",
      name: `Subtitle S${idx + 1}`,
      x: c.marginX + 0.36,
      y: 4.24,
      w: 6.68,
      h: 1.25,
      runs: [{ text: String(slide.subtitle ?? slide.body), sizePt: 14, color: "CBD5E1" }],
      lineHeight: 1.38,
    });
  }

  prims.push(...makeFooter(idx + 1, total, slide.footer, true, theme));
  return { background: bgSpec, primitives: prims, transition: slide.transition ?? "fade", speakerNotes: slide.speakerNotes ?? "", notesMeta: slide.notesMeta ?? null, hidden: slide.hidden === true };
}

/** 21. faq-grid */
export function renderFaqGrid(slide, idx, total, theme) {
  const c = baseColors(slide, theme);
  const prims = [...headerPrims(slide, idx, c, theme)];
  const items = Array.isArray(slide.faqs) && slide.faqs.length > 0
    ? slide.faqs.slice(0, 6)
    : [
      { q: "How are approvals enforced?", a: "Every state change requires explicit human approval or valid standing authorization." },
      { q: "How is drift verified?", a: "Independent authoritative observations confirm expected effects after execution." },
      { q: "Can this run across 50+ subscriptions?", a: "Yes, multi-subscription discovery and continuous monitoring scale horizontally." },
      { q: "Are secrets stored in slides?", a: "No. Repository artifacts remain customer-agnostic and free of credentials." },
    ];
  const contentW = SLIDE_WIDTH_IN - c.marginX * 2;
  const cols = 2;
  const rows = Math.ceil(items.length / cols);
  const gapX = 0.24;
  const gapY = 0.18;
  const cardW = (contentW - gapX) / cols;
  const cardH = (4.85 - gapY * (rows - 1)) / rows;

  items.forEach((f, fi) => {
    const col = fi % cols;
    const row = Math.floor(fi / cols);
    const x = c.marginX + col * (cardW + gapX);
    const y = 1.9 + row * (cardH + gapY);
    prims.push({
      kind: "shape",
      name: `FAQ Card ${fi + 1}`,
      geom: "roundRect",
      cornerRadius: 8000,
      x,
      y,
      w: cardW,
      h: cardH,
      fill: c.cardBg,
      border: c.cardBorder,
    });
    prims.push({
      kind: "text",
      name: `Card Title ${fi + 1}`,
      x: x + 0.18,
      y: y + 0.12,
      w: cardW - 0.36,
      h: 0.4,
      runs: [
        { text: `Q${fi + 1}. `, bold: true, sizePt: 12.5, color: c.accent },
        { text: String(f.q ?? f.question ?? ""), bold: true, sizePt: 12.5, color: c.primary },
      ],
    });
    prims.push({
      kind: "text",
      name: `Card Body ${fi + 1}`,
      x: x + 0.18,
      y: y + 0.52,
      w: cardW - 0.36,
      h: cardH - 0.62,
      runs: [{ text: String(f.a ?? f.answer ?? ""), sizePt: 11, color: c.secondary }],
      lineHeight: 1.3,
    });
  });

  prims.push(...makeFooter(idx + 1, total, slide.footer, c.dark, theme));
  return { background: c.bg, primitives: prims, transition: slide.transition ?? "fade", speakerNotes: slide.speakerNotes ?? "", notesMeta: slide.notesMeta ?? null, hidden: slide.hidden === true };
}

/** 22. freeform-blank */
export function renderFreeformBlank(slide, idx, total, theme) {
  const c = baseColors(slide, theme);
  const prims = [];
  if (slide.showFooter !== false) {
    prims.push(...makeFooter(idx + 1, total, slide.footer, c.dark, theme));
  }
  return {
    background: slide.background ?? c.bg,
    primitives: prims,
    transition: slide.transition ?? "fade",
    speakerNotes: slide.speakerNotes ?? "",
    notesMeta: slide.notesMeta ?? null,
    hidden: slide.hidden === true,
  };
}
