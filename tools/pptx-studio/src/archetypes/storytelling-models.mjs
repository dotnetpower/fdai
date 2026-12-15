/** Storytelling & conceptual model archetypes (Items 7-12): case study, editorial quote, hero metric, funnel, pyramid, venn. */
import { SLIDE_WIDTH_IN, makeFooter, makePill, normalizeRuns } from "./shared.mjs";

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

/** 7. case-study-spotlight */
export function renderCaseStudySpotlight(slide, idx, total, theme) {
  const c = baseColors(slide, theme);
  const prims = [...headerPrims(slide, idx, c, theme)];
  const contentW = SLIDE_WIDTH_IN - c.marginX * 2;

  prims.push({
    kind: "shape",
    name: "Customer Profile Bar",
    geom: "roundRect",
    cornerRadius: 8000,
    x: c.marginX,
    y: 1.78,
    w: contentW,
    h: 0.72,
    fill: c.dark ? "1E293B" : "F8FAFC",
    border: c.cardBorder,
    text: {
      runs: [
        { text: `${slide.customer ?? "Enterprise Profile"}  ·  `, bold: true, sizePt: 13.5, color: c.primary },
        { text: String(slide.industry ?? "Cloud Operations"), sizePt: 12, color: c.secondary },
      ],
      valign: "middle",
      paddingIn: { l: 0.2, r: 0.2, t: 0.06, b: 0.06 },
    },
  });

  const blocks = [
    { label: "01 CHALLENGE", title: slide.challengeTitle ?? "Challenge", body: slide.challenge ?? "Operational bottleneck and manual triage overhead." },
    { label: "02 SOLUTION", title: slide.solutionTitle ?? "Solution", body: slide.solution ?? "Deterministic policy checks and continuous telemetry." },
    { label: "03 OUTCOME", title: slide.outcomeTitle ?? "Measured Outcome", body: slide.outcome ?? "Reduced incident triage time with verifiable audit trail.", metric: slide.outcomeMetric },
  ];
  const gap = 0.24;
  const colW = (contentW - gap * 2) / 3;
  blocks.forEach((b, bi) => {
    const x = c.marginX + bi * (colW + gap);
    prims.push({
      kind: "shape",
      name: `Case Block ${bi + 1}`,
      geom: "roundRect",
      cornerRadius: 10000,
      x,
      y: 2.74,
      w: colW,
      h: 3.92,
      fill: bi === 2 ? (c.dark ? "172554" : "EFF6FF") : c.cardBg,
      border: bi === 2 ? { color: c.accent, widthPt: 1.1 } : c.cardBorder,
    });
    prims.push({
      kind: "text",
      name: `Case Label ${bi + 1}`,
      x: x + 0.22,
      y: 2.94,
      w: colW - 0.44,
      h: 0.28,
      runs: [{ text: b.label, bold: true, sizePt: 10.5, color: c.accent }],
    });
    prims.push({
      kind: "text",
      name: `Card Title ${bi + 1}`,
      x: x + 0.22,
      y: 3.28,
      w: colW - 0.44,
      h: 0.4,
      runs: [{ text: b.title, bold: true, sizePt: 16, color: c.primary }],
    });
    if (b.metric) {
      prims.push({
        kind: "text",
        name: "KPI Value 1",
        x: x + 0.22,
        y: 3.76,
        w: colW - 0.44,
        h: 0.65,
        runs: [{ text: String(b.metric), bold: true, sizePt: 30, color: c.accent }],
      });
    }
    prims.push({
      kind: "text",
      name: `Card Body ${bi + 1}`,
      x: x + 0.22,
      y: b.metric ? 4.5 : 3.82,
      w: colW - 0.44,
      h: 1.9,
      runs: [{ text: String(b.body), sizePt: 12.5, color: c.secondary }],
      lineHeight: 1.38,
    });
  });

  prims.push(...makeFooter(idx + 1, total, slide.footer, c.dark, theme));
  return { id: slide.id ?? `slide-${idx + 1}`, archetype: slide.archetype ?? "storytelling", background: c.bg, primitives: prims, transition: slide.transition ?? "fade", speakerNotes: slide.speakerNotes ?? "", notesMeta: slide.notesMeta ?? null, hidden: slide.hidden === true };
}

/** 8. quote-editorial */
export function renderQuoteEditorial(slide, idx, total, theme) {
  const c = baseColors(slide, theme);
  const prims = [];
  if (slide.eyebrow) prims.push(makePill(`Eyebrow S${idx + 1}`, c.marginX, 0.72, 2.4, 0.3, slide.eyebrow, c.dark, theme));
  prims.push({
    kind: "text",
    name: "Quote Mark",
    x: c.marginX,
    y: 1.05,
    w: 1.3,
    h: 1.28,
    runs: [{ text: "\u201C", fontRole: "serif", sizePt: 72, bold: true, color: c.accent }],
  });
  prims.push({
    kind: "text",
    name: `Headline S${idx + 1}`,
    irField: "title",
    x: c.marginX + 0.3,
    y: 2.05,
    w: SLIDE_WIDTH_IN - c.marginX * 2 - 0.6,
    h: 2.8,
    runs: normalizeRuns(slide.quote ?? slide.title ?? "Clarity comes from verifiable evidence, not assumptions.", c.accent, true),
    fontRole: "serif",
    sizePt: 30,
    italic: true,
    color: c.primary,
    lineHeight: 1.3,
    valign: "middle",
  });
  prims.push({
    kind: "shape",
    name: "Speaker Card",
    geom: "roundRect",
    cornerRadius: 8000,
    x: c.marginX + 0.3,
    y: 5.2,
    w: 5.6,
    h: 0.96,
    fill: c.cardBg,
    border: c.cardBorder,
    text: {
      paragraphs: [
        { runs: [{ text: String(slide.speaker ?? "Executive Sponsor"), bold: true, sizePt: 14, color: c.primary }] },
        { runs: [{ text: String(slide.role ?? "Cloud Platform Leadership"), sizePt: 11.5, color: c.secondary }] },
      ],
      valign: "middle",
      paddingIn: { l: 0.22, r: 0.2, t: 0.1, b: 0.1 },
    },
  });
  prims.push(...makeFooter(idx + 1, total, slide.footer, c.dark, theme));
  return { id: slide.id ?? `slide-${idx + 1}`, archetype: slide.archetype ?? "storytelling", background: c.bg, primitives: prims, transition: slide.transition ?? "fade", speakerNotes: slide.speakerNotes ?? "", notesMeta: slide.notesMeta ?? null, hidden: slide.hidden === true };
}

/** 9. hero-metric-focus */
export function renderHeroMetricFocus(slide, idx, total, theme) {
  const c = baseColors(slide, theme);
  const prims = [...headerPrims(slide, idx, c, theme)];
  const contentW = SLIDE_WIDTH_IN - c.marginX * 2;

  prims.push({
    kind: "text",
    name: "KPI Value 1",
    x: c.marginX,
    y: 2.05,
    w: contentW * 0.56,
    h: 2.0,
    runs: [{ text: String(slide.metricValue ?? "99.95%"), fontRole: "display", sizePt: 86, bold: true, color: c.accent }],
    valign: "middle",
  });
  prims.push({
    kind: "text",
    name: "KPI Label 1",
    x: c.marginX,
    y: 4.15,
    w: contentW * 0.56,
    h: 0.5,
    runs: [{ text: String(slide.metricLabel ?? "Observed Service Availability"), bold: true, sizePt: 18, color: c.primary }],
  });
  prims.push({
    kind: "text",
    name: "Subtitle",
    x: c.marginX,
    y: 4.72,
    w: contentW * 0.56,
    h: 1.4,
    runs: [{ text: String(slide.caption ?? "Measured across production subscriptions over the trailing 30-day window."), sizePt: 13, color: c.secondary }],
    lineHeight: 1.38,
  });

  // Companion trend sparkline chart
  const trend = Array.isArray(slide.trend) && slide.trend.length > 1 ? slide.trend : [72, 79, 84, 91, 96, 99];
  prims.push({
    kind: "chart",
    name: "Hero Trend Chart",
    chartType: "area",
    x: c.marginX + contentW * 0.58,
    y: 2.2,
    w: contentW * 0.42,
    h: 3.85,
    dark: c.dark,
    title: slide.trendTitle ?? "Trend",
    categories: slide.trendLabels ?? trend.map((_, i) => `P${i + 1}`),
    series: [{ name: slide.metricLabel ?? "Trend", values: trend, color: c.accent }],
    showLegend: false,
  });

  prims.push(...makeFooter(idx + 1, total, slide.footer, c.dark, theme));
  return { id: slide.id ?? `slide-${idx + 1}`, archetype: slide.archetype ?? "storytelling", background: c.bg, primitives: prims, transition: slide.transition ?? "fade", speakerNotes: slide.speakerNotes ?? "", notesMeta: slide.notesMeta ?? null, hidden: slide.hidden === true };
}

/** 10. funnel-conversion */
export function renderFunnelConversion(slide, idx, total, theme) {
  const c = baseColors(slide, theme);
  const prims = [...headerPrims(slide, idx, c, theme)];
  const stages = Array.isArray(slide.stages) && slide.stages.length > 0
    ? slide.stages.slice(0, 5)
    : [{ label: "Signals", value: "10,000", rate: "100%" }, { label: "Correlated", value: "1,240", rate: "12.4%" }, { label: "Actionable", value: "148", rate: "1.5%" }, { label: "Verified Fix", value: "142", rate: "95.9%" }];
  const palette = ["2563EB", "0EA5E9", "06B6D4", "10B981", "6366F1"];
  const maxW = 7.2;
  const centerX = c.marginX + maxW / 2;
  const rowH = Math.min(0.86, 4.4 / stages.length);

  stages.forEach((st, si) => {
    const ratio = 1 - (si / Math.max(1, stages.length)) * 0.52;
    const w = maxW * ratio;
    const y = 2.05 + si * (rowH + 0.14);
    prims.push({
      kind: "shape",
      name: `Funnel Stage ${si + 1}`,
      geom: "roundRect",
      cornerRadius: 8000,
      x: centerX - w / 2,
      y,
      w,
      h: rowH,
      fill: palette[si % palette.length],
      border: "none",
      text: {
        runs: [
          { text: `${st.label ?? `Stage ${si + 1}`}  `, bold: true, sizePt: 13.5, color: "FFFFFF" },
          { text: String(st.value ?? ""), bold: true, sizePt: 15, color: "E0F2FE" },
        ],
        align: "center",
        valign: "middle",
      },
    });
    prims.push({
      kind: "text",
      name: `Funnel Rate ${si + 1}`,
      x: c.marginX + maxW + 0.3,
      y,
      w: SLIDE_WIDTH_IN - c.marginX * 2 - maxW - 0.3,
      h: rowH,
      runs: [
        { text: `${st.rate ?? ""}  `, bold: true, sizePt: 14, color: c.accent },
        { text: String(st.note ?? ""), sizePt: 11.5, color: c.secondary },
      ],
      valign: "middle",
    });
  });

  prims.push(...makeFooter(idx + 1, total, slide.footer, c.dark, theme));
  return { id: slide.id ?? `slide-${idx + 1}`, archetype: slide.archetype ?? "storytelling", background: c.bg, primitives: prims, transition: slide.transition ?? "fade", speakerNotes: slide.speakerNotes ?? "", notesMeta: slide.notesMeta ?? null, hidden: slide.hidden === true };
}

/** 11. layered-pyramid */
export function renderLayeredPyramid(slide, idx, total, theme) {
  const c = baseColors(slide, theme);
  const prims = [...headerPrims(slide, idx, c, theme)];
  const layers = Array.isArray(slide.layers) && slide.layers.length > 0
    ? slide.layers.slice(0, 5)
    : [{ title: "Strategy", detail: "Executive governance & SLO targets" }, { title: "Platform", detail: "Control plane & policy engine" }, { title: "Infrastructure", detail: "Multi-subscription cloud foundation" }];
  const palette = ["1D4ED8", "2563EB", "0EA5E9", "0D9488", "0F172A"];
  const maxW = 6.2;
  const centerX = c.marginX + maxW / 2;
  const rowH = Math.min(1.0, 4.45 / layers.length);

  layers.forEach((ly, li) => {
    const ratio = 0.38 + ((li + 1) / layers.length) * 0.62;
    const w = maxW * ratio;
    const y = 2.05 + li * (rowH + 0.12);
    prims.push({
      kind: "shape",
      name: `Pyramid Layer ${li + 1}`,
      geom: "roundRect",
      cornerRadius: 6000,
      x: centerX - w / 2,
      y,
      w,
      h: rowH,
      fill: palette[li % palette.length],
      border: "none",
      text: { runs: [{ text: String(ly.title ?? `Layer ${li + 1}`), bold: true, sizePt: 13.5, color: "FFFFFF" }], align: "center", valign: "middle" },
    });
    prims.push({
      kind: "shape",
      name: `Pyramid Desc ${li + 1}`,
      geom: "roundRect",
      cornerRadius: 6000,
      x: c.marginX + maxW + 0.35,
      y,
      w: SLIDE_WIDTH_IN - c.marginX * 2 - maxW - 0.35,
      h: rowH,
      fill: c.cardBg,
      border: c.cardBorder,
      text: { runs: [{ text: String(ly.detail ?? ""), sizePt: 12, color: c.secondary }], valign: "middle", paddingIn: { l: 0.18, r: 0.18, t: 0.06, b: 0.06 } },
    });
  });

  prims.push(...makeFooter(idx + 1, total, slide.footer, c.dark, theme));
  return { id: slide.id ?? `slide-${idx + 1}`, archetype: slide.archetype ?? "storytelling", background: c.bg, primitives: prims, transition: slide.transition ?? "fade", speakerNotes: slide.speakerNotes ?? "", notesMeta: slide.notesMeta ?? null, hidden: slide.hidden === true };
}

/** 12. venn-intersection */
export function renderVennIntersection(slide, idx, total, theme) {
  const c = baseColors(slide, theme);
  const prims = [...headerPrims(slide, idx, c, theme)];
  const sets = Array.isArray(slide.sets) && slide.sets.length >= 2
    ? slide.sets.slice(0, 3)
    : [{ label: "Deterministic Rules", color: "2563EB" }, { label: "Live Telemetry", color: "10B981" }, { label: "Human Governance", color: "8B5CF6" }];

  const positions = sets.length === 2
    ? [[3.8, 2.35], [6.2, 2.35]]
    : [[4.9, 1.95], [3.7, 3.35], [6.1, 3.35]];
  const diam = sets.length === 2 ? 3.5 : 3.0;

  sets.forEach((s, si) => {
    const [x, y] = positions[si];
    const col = s.color ?? ["2563EB", "10B981", "8B5CF6"][si % 3];
    prims.push({
      kind: "shape",
      name: `Venn Circle ${si + 1}`,
      geom: "ellipse",
      x,
      y,
      w: diam,
      h: diam,
      fill: { color: col, alpha: 0.22 },
      border: { color: col, widthPt: 1.5 },
      text: {
        runs: [{ text: String(s.label ?? `Set ${si + 1}`), bold: true, sizePt: 13.5, color: c.primary }],
        align: "center",
        valign: si === 0 && sets.length === 3 ? "top" : "middle",
        paddingIn: { l: 0.2, r: 0.2, t: 0.35, b: 0.2 },
      },
    });
  });

  if (slide.intersection) {
    prims.push({
      kind: "shape",
      name: "Venn Intersection",
      geom: "roundRect",
      cornerRadius: 50000,
      x: 5.2,
      y: sets.length === 2 ? 3.85 : 3.9,
      w: 2.9,
      h: 0.56,
      fill: c.dark ? "0F172A" : "0F172A",
      border: { color: c.accent, widthPt: 1.2 },
      text: { runs: [{ text: String(slide.intersection), bold: true, sizePt: 12, color: "FFFFFF" }], align: "center", valign: "middle" },
    });
  }

  prims.push(...makeFooter(idx + 1, total, slide.footer, c.dark, theme));
  return { id: slide.id ?? `slide-${idx + 1}`, archetype: slide.archetype ?? "storytelling", background: c.bg, primitives: prims, transition: slide.transition ?? "fade", speakerNotes: slide.speakerNotes ?? "", notesMeta: slide.notesMeta ?? null, hidden: slide.hidden === true };
}
